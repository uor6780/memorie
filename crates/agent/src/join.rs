//! How an agent joins by itself: the stable program path and the names agents use.

use crate::{clients::known_names, connect::shell_quote};
use anyhow::{Context, Result, ensure};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process,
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

/// Points the launcher to `exe`.
pub fn install_launcher(exe: &Path) -> Result<PathBuf> {
    let launcher = launcher()?;
    point(&launcher, exe)?;
    // Configurations written by earlier versions still name the one in the data folder.
    if let Ok(old) = store::data_dir().map(|dir| dir.join("bin").join(PROGRAM))
        && old != launcher
        && old.symlink_metadata().is_ok()
    {
        let _ = point(&old, exe);
    }
    Ok(launcher)
}

/// Replaces `launcher` in one step, so an agent never finds it missing.
fn point(launcher: &Path, exe: &Path) -> Result<()> {
    // The program may be running through the launcher itself.
    let exe = fs::canonicalize(exe).with_context(|| format!("cannot find {}", exe.display()))?;
    if fs::canonicalize(launcher).is_ok_and(|current| current == exe) {
        return Ok(());
    }
    let folder = launcher.parent().context("the launcher has no folder")?;
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder).with_context(|| format!("cannot create {}", folder.display()))?;
    let draft = folder.join(format!("memorie.{}.tmp", process::id()));
    let _ = fs::remove_file(&draft);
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
    Ok(())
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
