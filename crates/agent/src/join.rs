//! How an agent joins by itself: the stable program path and the names agents use.

use crate::{clients::known_names, connect::shell_quote};
use anyhow::{Context, Result, ensure};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process,
};

/// Lets another version read the version of a program in its file, without running it.
const MARK: &str = "memorie-program-version=";
#[used]
static MARKED: [u8; MARK.len() + env!("CARGO_PKG_VERSION").len() + 1] = {
    let (mark, version) = (MARK.as_bytes(), env!("CARGO_PKG_VERSION").as_bytes());
    let mut all = [b';'; MARK.len() + env!("CARGO_PKG_VERSION").len() + 1];
    let mut at = 0;
    while at < mark.len() + version.len() {
        all[at] = if at < mark.len() { mark[at] } else { version[at - mark.len()] };
        at += 1;
    }
    all
};
const PROGRAM: &str = if cfg!(windows) { "memorie.exe" } else { "memorie" };

/// The path every configuration uses. It is short, has no spaces of its own and stays the same when
/// the application moves.
pub fn launcher() -> Result<PathBuf> {
    let base = match env::var_os("MEMORIE_HOME").filter(|dir| !dir.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => env::home_dir().context("no home folder found; set MEMORIE_HOME")?.join(".memorie"),
    };
    Ok(base.join("bin").join(PROGRAM))
}

/// Refuses a program in a disk image, or in the temporary place macOS runs a download from: every agent would
/// lose it when the image is ejected.
pub fn check_place(exe: &Path) -> Result<()> {
    let is_moved = exe.components().any(|part| part.as_os_str() == "AppTranslocation");
    ensure!(!is_moved && !is_read_only(exe), "Move Memorie to the Applications folder first, then connect");
    Ok(())
}

#[cfg(target_os = "macos")]
fn is_read_only(path: &Path) -> bool {
    use std::{ffi::CString, mem::MaybeUninit, os::unix::ffi::OsStrExt};
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else { return false };
    let mut disk = MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: the path ends in a zero, and the result is read only after a success, which fills it.
    unsafe {
        libc::statfs(path.as_ptr(), disk.as_mut_ptr()) == 0
            && disk.assume_init().f_flags & libc::MNT_RDONLY as u32 != 0
    }
}

#[cfg(not(target_os = "macos"))]
fn is_read_only(_: &Path) -> bool {
    false
}

/// Whether macOS marked this file as a download. It then refuses to run it until the person allows the app.
#[cfg(target_os = "macos")]
fn is_download(path: &Path) -> bool {
    use std::{ffi::CString, os::unix::ffi::OsStrExt, ptr};
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else { return false };
    // SAFETY: both texts end in a zero, and without a buffer only the size is asked.
    unsafe { libc::getxattr(path.as_ptr(), c"com.apple.quarantine".as_ptr(), ptr::null_mut(), 0, 0, 0) >= 0 }
}

#[cfg(not(target_os = "macos"))]
fn is_download(_: &Path) -> bool {
    false
}

/// Whether agents run a copy of the command, and not a link to it.
pub fn is_copy(launcher: &Path) -> bool {
    launcher.symlink_metadata().is_ok_and(|found| found.is_file())
}

/// The app the copy came from, when the app there now has another command. Only opening that app may bring it:
/// the person has not allowed it yet.
pub fn newer_app() -> Option<PathBuf> {
    let launcher = launcher().ok().filter(|launcher| is_copy(launcher))?;
    let exe = PathBuf::from(fs::read_to_string(origin(&launcher)).ok()?);
    let (new, old) = (fs::read(&exe).ok()?, fs::read(&launcher).ok()?);
    // An older app put back in its place brings nothing.
    let is_same = new == old || version_in(&new).unwrap_or_default() < version_in(&old).unwrap_or_default();
    let app = exe.ancestors().find(|dir| dir.extension().is_some_and(|end| end == "app")).unwrap_or(&exe);
    (!is_same).then(|| app.to_owned())
}

/// A version, in an order where `1.2.0-beta` comes before `1.2.0`.
type Version = (u64, u64, u64, bool);

fn version(text: &str) -> Option<Version> {
    let (numbers, is_final) = text.split_once('-').map_or((text, true), |(numbers, _)| (numbers, false));
    let mut numbers = numbers.split('.').map(|number| number.parse().ok());
    let found = (numbers.next()??, numbers.next()??, numbers.next()??, is_final);
    numbers.next().is_none().then_some(found)
}

/// The version a program carries in its file. The ones up to 0.1.2 carry none.
fn version_in(program: &[u8]) -> Option<Version> {
    let mut rest = program;
    while let Some(at) = rest.windows(MARK.len()).position(|part| part == MARK.as_bytes()) {
        rest = &rest[at + MARK.len()..];
        let text = rest.split(|&byte| byte == b';').next().filter(|text| text.len() < 40);
        if let Some(found) = text.and_then(|text| version(std::str::from_utf8(text).ok()?)) {
            return Some(found);
        }
    }
    None
}

/// The version `launcher` runs, when it works and is newer than this one. Nothing is launched to find out, and
/// the file is only read when it is not the program that is starting.
fn newer_than_this(launcher: &Path, exe: &Path) -> Option<Version> {
    let current = fs::canonicalize(launcher).ok()?;
    let is_leaving = || check_place(&current).is_err() || current.components().any(|part| part.as_os_str() == ".Trash");
    if fs::canonicalize(exe).is_ok_and(|exe| exe == current) || !is_program(&current) || is_leaving() {
        return None;
    }
    // Reads the static, so that every build keeps it.
    let own = version_in(std::hint::black_box(&MARKED));
    version_in(&fs::read(&current).ok()?).filter(|found| Some(*found) > own)
}

#[cfg(unix)]
fn is_program(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata().is_ok_and(|found| found.is_file() && found.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_program(path: &Path) -> bool {
    path.is_file()
}

/// The version agents go on using because it is newer than this one.
pub fn kept_newer() -> Option<String> {
    let (major, minor, patch, is_final) = newer_than_this(&launcher().ok()?, &env::current_exe().ok()?)?;
    Some(format!("{major}.{minor}.{patch}{}", if is_final { "" } else { " (preview)" }))
}

/// The file that says where the copy came from.
fn origin(launcher: &Path) -> PathBuf {
    launcher.with_extension("origin")
}

/// Points the launcher to `exe`. For a downloaded app, which is running and so was allowed, the launcher is a
/// copy: an update that was not opened yet, or an app in the bin, must not stop the agents. A launcher that works
/// and runs a newer version stays as it is: opening an old copy of the app must not take agents back.
pub fn install_launcher(exe: &Path) -> Result<PathBuf> {
    let launcher = launcher()?;
    if let Some(base) = launcher.parent().and_then(Path::parent) {
        store::private_dir(base)?;
    }
    let is_newer = newer_than_this(&launcher, exe).is_some();
    if !is_newer {
        point(&launcher, exe)?;
    }
    let exe = if is_newer || is_download(exe) { &launcher } else { exe };
    // Configurations written by earlier versions still name the one in the data folder.
    if let Ok(old) = store::data_dir().map(|dir| dir.join("bin").join(PROGRAM))
        && old != launcher
        && old.symlink_metadata().is_ok()
        && newer_than_this(&old, exe).is_none()
    {
        let _ = point(&old, exe);
    }
    Ok(launcher)
}

/// Replaces `launcher` in one step, so an agent never finds it missing.
fn point(launcher: &Path, exe: &Path) -> Result<()> {
    // The program may be running through the launcher itself.
    let exe = fs::canonicalize(exe).with_context(|| format!("cannot find {}", exe.display()))?;
    let is_copied = is_download(&exe);
    if fs::canonicalize(launcher).is_ok_and(|current| current == exe) && (!is_copied || is_copy(launcher)) {
        return Ok(());
    }
    let folder = launcher.parent().context("the launcher has no folder")?;
    store::private_dir(folder)?;
    let draft = folder.join(format!("memorie.{}.tmp", process::id()));
    let _ = fs::remove_file(&draft);
    #[cfg(unix)]
    if is_copied {
        // Only the bytes: `fs::copy` would bring the mark of a download too.
        let content = fs::read(&exe)?;
        fs::write(origin(launcher), exe.to_string_lossy().as_bytes())?;
        if is_copy(launcher) && !is_download(launcher) && fs::read(launcher).is_ok_and(|current| current == content) {
            return Ok(());
        }
        if let Err(error) = write_program(&draft, &content).and_then(|()| fs::rename(&draft, launcher)) {
            let _ = fs::remove_file(&draft);
            return Err(error).with_context(|| format!("cannot write {}", launcher.display()));
        }
        return Ok(());
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&exe, &draft)?;
    #[cfg(not(unix))]
    fs::copy(&exe, &draft)?;
    if let Err(error) = fs::rename(&draft, launcher) {
        let _ = fs::remove_file(&draft);
        // Windows does not replace a program that is running; the old copy still works.
        if !(cfg!(windows) && launcher.is_file()) {
            return Err(error).with_context(|| format!("cannot replace {}", launcher.display()));
        }
    }
    let _ = fs::remove_file(origin(launcher));
    Ok(())
}

#[cfg(unix)]
fn write_program(path: &Path, content: &[u8]) -> std::io::Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let mut file = fs::OpenOptions::new().write(true).create_new(true).mode(0o755).open(path)?;
    file.write_all(content)?;
    file.sync_all()
}

/// The launcher as it is typed in a shell.
pub fn command(launcher: &Path) -> String {
    shell_quote(&launcher.to_string_lossy())
}

/// The id of the agent that calls itself `name`, such as `Claude Code` for `claude`.
pub fn find_client(name: &str) -> Option<&'static str> {
    let plain = |name: &str| {
        let name: String = name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
        let short = ["cli", "code", "agent"].iter().find_map(|end| name.strip_suffix(end));
        short.filter(|short| !short.is_empty()).unwrap_or(&name).to_owned()
    };
    let wanted = match plain(name).as_str() {
        "githubcopilot" => "vs".to_owned(),
        other => other.to_owned(),
    };
    known_names().find(|(id, name)| plain(id) == wanted || plain(name) == wanted).map(|(id, _)| id)
}

/// Refuses folders that hold more than one project.
pub fn check_root(root: &Path) -> Result<()> {
    let home = env::home_dir().map(|home| fs::canonicalize(&home).unwrap_or(home));
    let is_whole_account = home.is_some_and(|home| home.starts_with(root));
    let is_system = ["/System", "/usr", "/bin", "/sbin", "/etc", "/private/etc", "/Library", "/Applications", "/dev"]
        .iter()
        .any(|dir| root.starts_with(dir))
        || ["/opt", "/var", "/private/var", "/tmp", "/private/tmp", "/private", "/Volumes", "/home"]
            .iter()
            .any(|dir| root == Path::new(dir))
        || cfg!(windows)
            && env::var_os("SystemRoot").is_some_and(|dir| {
                root.starts_with(&dir) || fs::canonicalize(dir).is_ok_and(|dir| root.starts_with(dir))
            });
    ensure!(
        root.parent().is_some() && !is_whole_account && !is_system,
        "{} is not a project. Run this from the project's own folder; if that folder is not a Git \
         repository and one above it is, run 'git init' in it first",
        root.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_launcher_is_replaced_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = dir.path().join("bin/memorie");
        for name in ["one", "two"] {
            let exe = dir.path().canonicalize().unwrap().join(name);
            fs::write(&exe, name).unwrap();
            point(&launcher, &exe).unwrap();
            assert_eq!(fs::read_link(&launcher).unwrap(), exe);
        }
        assert_eq!(fs::read_dir(dir.path().join("bin")).unwrap().count(), 1);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_program_that_will_go_away_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("memorie");
        fs::write(&exe, "").unwrap();
        assert!(check_place(&exe).is_ok());
        // The system's own disk is read-only, as a disk image is.
        assert!(check_place(Path::new("/usr/bin/true")).is_err());
        let moved = "/private/var/folders/x/AppTranslocation/1/d/Memorie.app/Contents/MacOS/memorie";
        assert!(check_place(Path::new(moved)).is_err());
    }

    #[test]
    fn agents_are_found_by_the_name_they_use() {
        for (name, id) in [
            ("claude", "claude"), ("Claude Code", "claude"), ("claude-code", "claude"), ("codex-cli", "codex"),
            ("Gemini CLI", "gemini"), ("cursor-agent", "cursor"), ("GitHub Copilot", "vscode"),
            ("VS Code", "vscode"), ("copilot", "copilot-cli"), ("Roo Code", "roo"),
        ] {
            assert_eq!(find_client(name), Some(id), "{name}");
        }
        assert_eq!(find_client("NAME"), None);
        assert_eq!(find_client("code"), None);
    }

    #[test]
    fn wide_folders_are_not_projects() {
        assert!(check_root(Path::new("/")).is_err());
        assert!(check_root(&env::home_dir().unwrap().canonicalize().unwrap()).is_err());
        assert!(check_root(Path::new("/usr/lib")).is_err());
        assert!(check_root(&env::home_dir().unwrap().join("a-project")).is_ok());
    }
}
