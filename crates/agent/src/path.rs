//! The name `memorie` in the person's terminal.

use crate::{join, options::typed};
use anyhow::Result;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

/// `memorie` when a new terminal would find ours, else the launcher's path ready for a shell.
pub fn command_name() -> String {
    let Ok(launcher) = join::launcher() else { return "memorie".to_owned() };
    let found = shell_path().iter().map(|dir| dir.join("memorie")).find(|path| path.is_file());
    if found.is_some_and(|path| is_ours(&path, &launcher)) {
        return "memorie".to_owned();
    }
    typed(&launcher, env::home_dir().as_deref())
}

/// Puts `memorie` in a folder of the person's own `PATH`, as a link to `launcher`. Returns it, or
/// nothing when no folder is suitable. A file that is not ours stays as it is.
pub fn link_command(launcher: &Path) -> Result<Option<PathBuf>> {
    let Some(home) = env::home_dir().filter(|_| cfg!(unix)) else { return Ok(None) };
    // A test copy must not take over the person's command.
    if !launcher.starts_with(&home) {
        return Ok(None);
    }
    let is_account = ["/Users", "/home"].iter().any(|dir| home.starts_with(dir));
    link_in(&home, launcher, shell_path(), is_account)
}

#[cfg(unix)]
fn link_in(home: &Path, launcher: &Path, path: &[PathBuf], with_homebrew: bool) -> Result<Option<PathBuf>> {
    use std::os::unix::fs::MetadataExt;
    let owner = fs::metadata(home)?.uid();
    let homebrew = with_homebrew.then(|| PathBuf::from("/opt/homebrew/bin"));
    let folders = [Some(home.join(".local/bin")), homebrew, Some(home.join("bin")), Some(home.join(".cargo/bin"))];
    for folder in folders.into_iter().flatten().filter(|folder| path.contains(folder)) {
        if !folder.exists() && folder.starts_with(home) {
            let _ = fs::create_dir_all(&folder);
        }
        if !fs::metadata(&folder).is_ok_and(|found| found.is_dir() && found.uid() == owner) {
            continue;
        }
        let link = folder.join("memorie");
        if is_ours(&link, launcher) {
            return Ok(Some(link));
        }
        // Creating a link fails if anything has that name.
        if std::os::unix::fs::symlink(launcher, &link).is_ok() {
            return Ok(Some(link));
        }
    }
    Ok(None)
}

#[cfg(not(unix))]
fn link_in(_: &Path, _: &Path, _: &[PathBuf], _: bool) -> Result<Option<PathBuf>> {
    Ok(None)
}

fn is_ours(path: &Path, launcher: &Path) -> bool {
    fs::read_link(path).is_ok_and(|target| target == launcher)
        || fs::canonicalize(path).is_ok_and(|real| fs::canonicalize(launcher).is_ok_and(|ours| ours == real))
}

/// The folders a new terminal searches. An application started from the Dock has other ones, so the
/// person's shell is asked, once.
#[cfg(unix)]
fn shell_path() -> &'static [PathBuf] {
    use std::{
        io::Read,
        os::unix::process::CommandExt,
        process::{Command, Stdio},
        sync::{OnceLock, mpsc},
        thread,
        time::Duration,
    };
    static FOLDERS: OnceLock<Vec<PathBuf>> = OnceLock::new();
    FOLDERS.get_or_init(|| {
        let ask = || {
            let shell = env::var_os("SHELL").filter(|shell| !shell.is_empty()).unwrap_or("/bin/sh".into());
            let mut child = Command::new(shell)
                .args(["-l", "-i", "-c", "echo; echo memorie-path; /usr/bin/printenv PATH; echo memorie-end"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()
                .ok()?;
            let mut out = child.stdout.take()?;
            let (send, receive) = mpsc::channel();
            thread::spawn(move || {
                let (mut text, mut part) = (Vec::new(), [0; 4096]);
                while let Ok(count @ 1..) = out.read(&mut part) {
                    text.extend_from_slice(&part[..count]);
                    if String::from_utf8_lossy(&text).contains("memorie-end") {
                        break;
                    }
                }
                let _ = send.send(String::from_utf8_lossy(&text).into_owned());
            });
            let text = receive.recv_timeout(Duration::from_secs(4)).ok();
            let _ = child.kill();
            let _ = child.wait();
            let text = text?;
            let path = text.split("memorie-path\n").nth(1)?.lines().next()?;
            Some(env::split_paths(path).collect())
        };
        ask().unwrap_or_default()
    })
}

#[cfg(not(unix))]
fn shell_path() -> &'static [PathBuf] {
    &[]
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn the_command_is_linked_once_and_never_over_another_program() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let launcher = home.join(".memorie/bin/memorie");
        fs::create_dir_all(launcher.parent().unwrap()).unwrap();
        fs::write(&launcher, "ours").unwrap();
        let path = [home.join("bin"), home.join(".local/bin")];
        assert_eq!(link_in(home, &launcher, &[], false).unwrap(), None);
        for _ in 0..2 {
            assert_eq!(link_in(home, &launcher, &path, false).unwrap(), Some(home.join(".local/bin/memorie")));
        }
        fs::remove_file(home.join(".local/bin/memorie")).unwrap();
        fs::write(home.join(".local/bin/memorie"), "foreign").unwrap();
        assert_eq!(link_in(home, &launcher, &path, false).unwrap(), Some(home.join("bin/memorie")));
        assert_eq!(fs::read_to_string(home.join(".local/bin/memorie")).unwrap(), "foreign");
    }

    #[test]
    fn folders_that_do_not_fit_are_skipped() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("my home");
        let launcher = home.join(".memorie/bin/memorie");
        fs::create_dir_all(launcher.parent().unwrap()).unwrap();
        fs::write(&launcher, "ours").unwrap();
        // Not one of the usual folders, or not the person's.
        let other = [home.join("tools"), PathBuf::from("/usr/bin"), PathBuf::from("/usr/local/bin")];
        assert_eq!(link_in(&home, &launcher, &other, false).unwrap(), None);
        // One that cannot be written.
        let locked = home.join(".local/bin");
        fs::create_dir_all(&locked).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
        assert_eq!(link_in(&home, &launcher, std::slice::from_ref(&locked), false).unwrap(), None);
        let both = [locked, home.join("bin")];
        let link = link_in(&home, &launcher, &both, false).unwrap().unwrap();
        assert_eq!(link, home.join("bin/memorie"));
        assert_eq!(fs::read_to_string(&link).unwrap(), "ours");
        assert!(is_ours(&link, &launcher));
        // A broken link of someone else stays too.
        fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink("/no/such/memorie", &link).unwrap();
        assert_eq!(link_in(&home, &launcher, &both, false).unwrap(), None);
        assert_eq!(fs::read_link(&link).unwrap(), Path::new("/no/such/memorie"));
    }
}
