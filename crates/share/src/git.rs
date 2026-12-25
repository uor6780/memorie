//! Git, only through commands that never touch the working tree, ask a question or run a hook.

use anyhow::{Context, Result, anyhow, bail, ensure};
use std::{
    collections::BTreeSet,
    env,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub const BRANCH: &str = "refs/heads/memorie-map";
const LOCAL: Duration = Duration::from_secs(20);
const NETWORK: Duration = Duration::from_secs(60);

pub struct Git {
    root: PathBuf,
    ssh: String,
}

pub struct Output {
    pub ok: bool,
    pub out: Vec<u8>,
    pub err: String,
}

impl Git {
    pub fn new(root: &Path) -> Result<Self> {
        let mut git = Self { root: root.to_path_buf(), ssh: String::new() };
        let done = git.run(&["rev-parse", "--show-toplevel"], b"", LOCAL)?;
        let top = String::from_utf8_lossy(&done.out).trim().to_owned();
        ensure!(
            !(done.ok && top.is_empty()) && !done.err.contains("not a git repository") && !done.err.contains("must be run in a work tree"),
            "the map is shared through a Git repository, and this project is not a Git working copy"
        );
        ensure!(done.ok, "git cannot read this repository: {}", digest::clean(&done.err));
        let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        ensure!(
            real(Path::new(&top)) == real(root),
            "this project is a folder inside a larger Git repository, and the map is shared for a whole repository; \
             run the command with --project on the repository's top folder"
        );
        let ssh = env::var("GIT_SSH_COMMAND").ok().or_else(|| git.text(&["config", "core.sshCommand"]).ok()).filter(|ssh| !ssh.is_empty());
        // GIT_SSH names a program that takes no options from here, and Git only reads it without a command.
        if ssh.is_some() || env::var_os("GIT_SSH").is_none_or(|name| name.is_empty()) {
            // A connection left open for later would hold our pipes until the time limit.
            git.ssh = format!("{} -o BatchMode=yes -o ControlMaster=no -o ConnectTimeout=20", ssh.unwrap_or_else(|| "ssh".into()));
        }
        Ok(git)
    }

    pub fn run(&self, args: &[&str], input: &[u8], limit: Duration) -> Result<Output> {
        let mut command = Command::new("git");
        command
            .current_dir(&self.root)
            .args(["-c", "core.hooksPath=/dev/null", "-c", "protocol.ext.allow=never", "-c", "core.fsmonitor=false"])
            .args(["-c", "gc.auto=0", "-c", "maintenance.auto=false", "-c", "push.gpgSign=false"])
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "never")
            .env("GIT_ASKPASS", "true")
            .env("SSH_ASKPASS_REQUIRE", "never")
            .env("LC_ALL", "C");
        for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR", "GIT_OBJECT_DIRECTORY", "GIT_NAMESPACE"] {
            command.env_remove(name);
        }
        if !self.ssh.is_empty() {
            command.env("GIT_SSH_COMMAND", &self.ssh);
        }
        for who in ["AUTHOR", "COMMITTER"] {
            command
                .env(format!("GIT_{who}_NAME"), "Memorie")
                .env(format!("GIT_{who}_EMAIL"), "memorie@localhost")
                // The computer's time zone would tell where the person is.
                .env(format!("GIT_{who}_DATE"), format!("@{} +0000", store::now() / 1000));
        }
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("cannot run git")?;
        if let Some(mut stdin) = child.stdin.take() {
            let input = input.to_vec();
            thread::spawn(move || stdin.write_all(&input));
        }
        let end = Instant::now() + limit;
        let out = drain(child.stdout.take());
        let err = drain(child.stderr.take());
        let left = || end.saturating_duration_since(Instant::now());
        let read = out.recv_timeout(left()).and_then(|out| Ok((out, err.recv_timeout(left())?)));
        let Ok((out, err)) = read else {
            #[cfg(unix)]
            let _ = Command::new("kill").args(["-9", &format!("-{}", child.id())]).stderr(Stdio::null()).status();
            let _ = child.kill();
            let _ = child.wait();
            bail!("git took too long and was stopped");
        };
        Ok(Output { ok: child.wait()?.success(), out, err: String::from_utf8_lossy(&err).trim().to_owned() })
    }

    fn bytes(&self, args: &[&str], input: &[u8]) -> Result<Vec<u8>> {
        let done = self.run(args, input, LOCAL)?;
        ensure!(done.ok, "git {}: {}", args[0], digest::clean(&done.err));
        Ok(done.out)
    }

    pub fn text(&self, args: &[&str]) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.bytes(args, b"")?).trim().to_owned())
    }

    /// `origin`, or the only other remote there is.
    pub fn remote(&self) -> Result<Option<String>> {
        let names = self.text(&["remote"])?;
        let names: Vec<&str> = names.lines().filter(|name| !name.starts_with('-')).collect();
        Ok(names.iter().find(|name| **name == "origin").or(names.first()).map(|name| (*name).to_owned()))
    }

    pub fn commit_at(&self, name: &str) -> Option<String> {
        self.text(&["rev-parse", "--verify", "--quiet", &format!("{name}^{{commit}}")]).ok().filter(|id| !id.is_empty())
    }

    /// Brings the branch of `source`, a remote or an address already checked. `None` when it has no such branch.
    pub fn fetch(&self, source: &str, into: &str) -> Result<Option<String>> {
        let refs = format!("+{BRANCH}:{into}");
        let args = ["fetch", "--quiet", "--no-tags", "--no-recurse-submodules", "--no-write-fetch-head", "--", source, &refs];
        let done = self.run(&args, b"", NETWORK).map_err(|error| anyhow!("cannot reach the repository's remote: {error}"))?;
        if done.ok {
            return Ok(self.commit_at(into));
        }
        if done.err.contains("couldn't find remote ref") {
            return Ok(None);
        }
        bail!("cannot reach the repository's remote: {}", digest::clean(&done.err));
    }

    /// Never forced: false when the remote does not take it.
    pub fn push(&self, remote: &str, commit: &str) -> Result<bool> {
        let refs = format!("{commit}:{BRANCH}");
        Ok(self.run(&["push", "--quiet", "--no-verify", "--no-follow-tags", "--recurse-submodules=no", "--", remote, &refs], b"", NETWORK)?.ok)
    }

    pub fn file(&self, commit: &str, name: &str, max: usize) -> Result<Option<Vec<u8>>> {
        let object = format!("{commit}:{name}");
        let Ok(size) = self.text(&["cat-file", "-s", &object]) else { return Ok(None) };
        ensure!(size.parse::<usize>()? <= max, "{name} in the branch memorie-map is too large to be a map");
        self.bytes(&["cat-file", "blob", &object], b"").map(Some)
    }

    /// Which of these paths the repository leaves out with .gitignore.
    pub fn ignored(&self, paths: &BTreeSet<String>) -> Result<BTreeSet<String>> {
        // Git refuses the whole list for one path behind a link, and such a path is never in the repository.
        let is_linked = |path: &str| {
            Path::new(path).ancestors().skip(1).any(|dir| !dir.as_os_str().is_empty() && self.root.join(dir).is_symlink())
        };
        let (mut left_out, asked): (BTreeSet<_>, BTreeSet<_>) = paths.iter().cloned().partition(|path| is_linked(path));
        if asked.is_empty() {
            return Ok(left_out);
        }
        let list = asked.iter().fold(String::new(), |list, path| list + "./" + path + "\0");
        let done = self.run(&["check-ignore", "-z", "--no-index", "--stdin"], list.as_bytes(), LOCAL)?;
        // It also says no when it found none.
        ensure!(done.ok || done.err.is_empty(), "git check-ignore: {}", digest::clean(&done.err));
        let found = String::from_utf8_lossy(&done.out);
        let mut found: BTreeSet<String> = found.split('\0').filter_map(|path| path.strip_prefix("./")).map(str::to_owned).collect();
        if !found.is_empty() {
            // What is in the repository already is not private, whatever .gitignore says.
            let tracked = self.bytes(&["ls-files", "-z"], b"")?;
            for path in String::from_utf8_lossy(&tracked).split('\0') {
                for (at, _) in path.match_indices('/').chain([(path.len(), "")]) {
                    found.remove(&path[..at]);
                }
            }
        }
        left_out.append(&mut found);
        Ok(left_out)
    }

    /// Saves a commit with exactly these files, without a working tree.
    pub fn commit(&self, files: &[(&str, &[u8])], parent: Option<&str>) -> Result<String> {
        let mut tree = String::new();
        for (name, content) in files {
            let id = self.bytes(&["hash-object", "-w", "--stdin"], content)?;
            tree += &format!("100644 blob {}\t{name}\n", String::from_utf8_lossy(&id).trim());
        }
        let tree = String::from_utf8(self.bytes(&["mktree"], tree.as_bytes())?)?;
        let mut args = vec!["commit-tree", tree.trim(), "-m", "Update the Memorie map [skip ci]"];
        if let Some(parent) = parent {
            args.extend(["-p", parent]);
        }
        self.text(&args)
    }
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        let _ = send.send(bytes);
    });
    receive
}
