//! Which version agents run when more than one copy of Memorie is on the computer.
#![cfg(unix)]

use std::{
    env, fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
};

struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Self {
        let home = Self(tempfile::tempdir().unwrap());
        fs::create_dir_all(home.path(".memorie/bin")).unwrap();
        home
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().canonicalize().unwrap().join(name)
    }

    fn launcher(&self) -> PathBuf {
        self.path(".memorie/bin/memorie")
    }

    /// The link in the data folder that configurations of earlier versions name.
    fn old_link(&self) -> PathBuf {
        let data = if cfg!(target_os = "macos") { "Library/Application Support/memorie" } else { ".local/share/memorie" };
        self.path(data).join("bin/memorie")
    }

    /// A program of another version; the ones up to 0.1.2 do not say theirs.
    fn program(&self, name: &str, version: Option<&str>) -> PathBuf {
        let file = self.path(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let mark = version.map_or(String::new(), |version| format!("# memorie-program-version={version};\n"));
        fs::write(&file, format!("#!/bin/sh\n# memorie-program-version=\n{mark}")).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        file
    }

    fn link(&self, link: &Path, target: &Path) {
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        let _ = fs::remove_file(link);
        symlink(target, link).unwrap();
    }

    /// What the app does each time it starts.
    fn start(&self) {
        let output = Command::new(env::current_exe().unwrap())
            .args(["--exact", "starts_the_app"])
            .env_remove("MEMORIE_HOME")
            .env_remove("XDG_DATA_HOME")
            .env("HOME", self.path(""))
            .env("MEMORIE_TEST_START", env!("CARGO_BIN_EXE_memorie"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }

    fn install(&self) -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_memorie"))
            .args(["install", "cursor"])
            .current_dir(self.0.path())
            .env_clear()
            .env("HOME", self.path(""))
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    }
}

fn this() -> PathBuf {
    fs::canonicalize(env!("CARGO_BIN_EXE_memorie")).unwrap()
}

#[test]
fn starts_the_app() {
    if let Some(exe) = env::var_os("MEMORIE_TEST_START") {
        agent::install_launcher(Path::new(&exe)).unwrap();
    }
}

#[test]
fn an_older_version_never_replaces_a_newer_one() {
    let home = Home::new();
    let newer = home.program("Applications/Memorie.app/Contents/MacOS/memorie", Some("99.0.1"));
    home.link(&home.launcher(), &newer);
    home.link(&home.old_link(), &newer);
    home.start();
    assert_eq!(fs::read_link(home.launcher()).unwrap(), newer);
    assert_eq!(fs::read_link(home.old_link()).unwrap(), newer);

    let text = home.install();
    assert!(text.contains("Agents keep using Memorie 99.0.1") && text.contains("newer"), "{text}");
    assert_eq!(fs::read_link(home.launcher()).unwrap(), newer);
    let settings = fs::read_to_string(home.path(".cursor/mcp.json")).unwrap();
    assert!(settings.contains(".memorie/bin/memorie"), "{settings}");

    // The other link is repaired towards the newer one too, and so is one to an old version.
    for broken in [home.path("gone"), home.program("old", None)] {
        home.link(&home.old_link(), &broken);
        home.start();
        assert_eq!(fs::canonicalize(home.old_link()).unwrap(), newer);
    }
    // A copy, as a downloaded app leaves it, stays as well.
    fs::remove_file(home.launcher()).unwrap();
    fs::copy(&newer, home.launcher()).unwrap();
    home.start();
    assert_eq!(fs::read(home.launcher()).unwrap(), fs::read(&newer).unwrap());
}

#[test]
fn an_equal_or_newer_version_takes_its_place() {
    let own = env!("CARGO_PKG_VERSION");
    for version in [None, Some("0.0.9"), Some(own), Some(&format!("{own}-beta")), Some("no version")] {
        let home = Home::new();
        let other = home.program("other", version);
        home.link(&home.launcher(), &other);
        home.link(&home.old_link(), &other);
        home.start();
        assert_eq!(fs::read_link(home.launcher()).unwrap(), this(), "{version:?}");
        assert_eq!(fs::read_link(home.old_link()).unwrap(), this(), "{version:?}");
        assert!(!home.install().contains("keep using"), "{version:?}");
    }
}

#[test]
fn a_launcher_that_does_not_work_is_always_repaired() {
    let home = Home::new();
    let newer = home.program("newer", Some("99.0.0"));
    fs::set_permissions(&newer, fs::Permissions::from_mode(0o644)).unwrap();
    let binned = home.program(".Trash/Memorie.app/Contents/MacOS/memorie", Some("99.0.0"));
    fs::create_dir(home.path("folder")).unwrap();
    for target in [home.path("gone"), home.path("folder"), newer, binned] {
        home.link(&home.launcher(), &target);
        home.start();
        assert_eq!(fs::read_link(home.launcher()).unwrap(), this(), "{}", target.display());
    }
    fs::remove_file(home.launcher()).unwrap();
    home.start();
    assert_eq!(fs::read_link(home.launcher()).unwrap(), this());
}

/// The program must carry its own version, or a later one could not tell.
#[test]
fn the_program_says_its_version_in_its_file() {
    let mark = format!("memorie-program-version={};", env!("CARGO_PKG_VERSION"));
    let program = fs::read(this()).unwrap();
    assert!(program.windows(mark.len()).any(|part| part == mark.as_bytes()));
}
