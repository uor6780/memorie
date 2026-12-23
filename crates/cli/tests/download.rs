//! A downloaded app gives agents a copy of its command, and any other build a link. No quarantined file is run
//! here: macOS would show a message.
#![cfg(target_os = "macos")]

use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const MARK: &str = "com.apple.quarantine";
const VALUE: &str = "0083;65a00000;Safari;";

struct Place {
    dir: tempfile::TempDir,
}

impl Place {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("work/.git")).unwrap();
        Self { dir }
    }

    fn path(&self, path: &str) -> PathBuf {
        self.dir.path().canonicalize().unwrap().join(path)
    }

    /// An app whose command differs from the ones with another `name` only in its signature.
    fn app(&self, name: &str, is_download: bool) -> PathBuf {
        let exe = self.path("Memorie.app/Contents/MacOS/memorie");
        let _ = fs::remove_dir_all(self.path("Memorie.app"));
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, fs::read(env!("CARGO_BIN_EXE_memorie")).unwrap()).unwrap();
        ok(Command::new("chmod").arg("755").arg(&exe));
        ok(Command::new("codesign").args(["--force", "--sign", "-", "--identifier", name]).arg(&exe));
        if is_download {
            ok(Command::new("xattr").args(["-w", MARK, VALUE]).arg(&exe));
        }
        exe
    }

    /// What the app does when it starts, in a process with its own data folder.
    fn start(&self, exe: &Path) {
        ok(Command::new(env::current_exe().unwrap())
            .args(["--exact", "starts_the_app"])
            .env("HOME", self.path("home"))
            .env("MEMORIE_HOME", self.path("data"))
            .env("MEMORIE_TEST_EXE", exe));
    }

    fn launcher(&self) -> PathBuf {
        self.path("data/bin/memorie")
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(self.launcher());
        command.args(args).current_dir(self.path("work"));
        command.env("HOME", self.path("home")).env("MEMORIE_HOME", self.path("data"));
        command
    }
}

fn ok(command: &mut Command) -> String {
    let output = command.output().unwrap();
    assert!(output.status.success(), "{command:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn is_marked(path: &Path) -> bool {
    Command::new("xattr").args(["-p", MARK]).arg(path).output().unwrap().status.success()
}

#[test]
fn starts_the_app() {
    if let Some(exe) = env::var_os("MEMORIE_TEST_EXE") {
        agent::install_launcher(Path::new(&exe)).unwrap();
    }
}

#[test]
fn a_download_is_copied_without_its_mark() {
    let place = Place::new();
    let exe = place.app("one", true);
    place.start(&exe);
    let launcher = place.launcher();
    assert!(launcher.symlink_metadata().unwrap().is_file());
    assert_eq!(fs::read(&launcher).unwrap(), fs::read(&exe).unwrap());
    assert!(is_marked(&exe) && !is_marked(&launcher), "only the copy is without the mark");
    ok(Command::new("codesign").args(["--verify", "--strict"]).arg(&launcher));

    // Starting again changes nothing.
    let before = launcher.metadata().unwrap().modified().unwrap();
    place.start(&exe);
    assert_eq!(launcher.metadata().unwrap().modified().unwrap(), before);
    assert_eq!(fs::read_dir(place.path("data/bin")).unwrap().count(), 2);

    // Without the app, the command and its removal still work.
    ok(&mut place.command(&["install", "cursor"]));
    fs::remove_dir_all(place.path("Memorie.app")).unwrap();
    assert!(!ok(&mut place.command(&["guide"])).is_empty());
    assert!(place.path("home/.cursor/mcp.json").exists());
    ok(&mut place.command(&["uninstall", "cursor"]));
    assert!(!place.path("home/.cursor/mcp.json").exists());
}

#[test]
fn a_new_version_replaces_the_copy_under_a_running_server() {
    let place = Place::new();
    place.start(&place.app("one", true));
    let mut server = place.command(&["mcp"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let (mut input, mut output) = (server.stdin.take().unwrap(), BufReader::new(server.stdout.take().unwrap()));
    let mut ask = |text: &str| {
        writeln!(input, "{text}").unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        line
    };
    let hello = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"claude-code","version":"1"}}}"#;
    assert!(ask(hello).contains("\"result\""));

    // Until the new app is opened, agents keep the old command, and it says so.
    let new = place.app("two", true);
    let old = fs::read(place.launcher()).unwrap();
    let text = ok(&mut place.command(&["install", "cursor"]));
    assert!(text.contains("open it once") && text.contains("Memorie.app"), "{text}");
    assert_eq!(fs::read(place.launcher()).unwrap(), old, "only the app may bring the new command");

    place.start(&new);
    assert_eq!(fs::read(place.launcher()).unwrap(), fs::read(&new).unwrap());
    assert!(ask(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).contains("memory_search"));
    assert!(!ok(&mut place.command(&["install", "cursor"])).contains("open it once"));
    drop(ask);
    drop(input);
    assert!(server.wait().unwrap().success());
}

#[test]
fn other_builds_keep_the_link() {
    let place = Place::new();
    let exe = place.app("one", false);
    place.start(&exe);
    assert_eq!(fs::read_link(place.launcher()).unwrap(), exe);
    assert_eq!(fs::read_dir(place.path("data/bin")).unwrap().count(), 1);
    // A link made before the download is replaced too, and a later build of one's own brings it back.
    let download = place.app("one", true);
    place.start(&download);
    assert!(place.launcher().symlink_metadata().unwrap().is_file());
    place.start(&place.app("one", false));
    assert_eq!(fs::read_link(place.launcher()).unwrap(), exe);
    assert_eq!(fs::read_dir(place.path("data/bin")).unwrap().count(), 1);
}
