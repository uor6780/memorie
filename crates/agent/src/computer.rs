//! Facts about this computer that decide how a command is written. A chat that does not know them pays a refused
//! call to find out. Each one is looked up when it is told, without starting a program.

use std::{
    env,
    path::{Path, PathBuf},
};

/// Folders that a person's shell often adds, and that a hook may not have.
const USUAL: [&str; 3] = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"];
const USUAL_AT_HOME: [&str; 2] = [".pyenv/shims", ".local/bin"];
/// Without one of these, the `python3` that comes with macOS only offers to install something.
const DEVELOPER_TOOLS: [&str; 2] = ["/Library/Developer/CommandLineTools", "/Applications/Xcode.app"];

/// The facts that `known`, what was already refused here, does not tell.
pub(crate) fn facts(known: &[String]) -> Vec<String> {
    let mut folders: Vec<PathBuf> = env::var_os("PATH").map(|path| env::split_paths(&path).collect()).unwrap_or_default();
    // The first one found is the one that runs, so the folders of the shell keep their place.
    let sed = found(&folders, "sed");
    let in_path = folders.len();
    folders.extend(USUAL.iter().map(PathBuf::from));
    if let Some(home) = env::home_dir() {
        folders.extend(USUAL_AT_HOME.iter().map(|folder| home.join(folder)));
    }
    let has_tools = !cfg!(target_os = "macos") || DEVELOPER_TOOLS.iter().any(|folder| Path::new(folder).exists());
    let is_bsd_sed = cfg!(target_os = "macos") && sed.is_some_and(|sed| sed == Path::new("/usr/bin/sed"));
    let mut facts = Vec::new();
    if is_only_python3(&folders, in_path, has_tools) && !known.iter().any(|line| line.contains("`python ")) {
        facts.push("- `python3` is installed; no `python` in PATH.".to_owned());
    }
    if is_bsd_sed && !known.iter().any(|line| line.contains("sed -i")) {
        facts.push("- `sed` is the one of macOS: in place is `sed -i '' ...`.".to_owned());
    }
    facts
}

/// Only the first `in_path` folders are known to be the shell's. When they do not have `python3`, the person's shell
/// looks elsewhere, and nothing is known about it.
fn is_only_python3(folders: &[PathBuf], in_path: usize, has_tools: bool) -> bool {
    found(folders, "python").is_none()
        && folders[..in_path]
            .iter()
            .any(|folder| folder.join("python3").is_file() && (has_tools || folder != Path::new("/usr/bin")))
}

fn found(folders: &[PathBuf], program: &str) -> Option<PathBuf> {
    folders.iter().map(|folder| folder.join(program)).find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn python_is_told_only_when_the_other_name_does_not_exist() {
        let dir = tempfile::tempdir().unwrap();
        let folders = [dir.path().join("a"), dir.path().join("b")];
        folders.iter().for_each(|folder| fs::create_dir(folder).unwrap());
        assert!(!is_only_python3(&folders, 2, true));
        fs::write(folders[1].join("python3"), "").unwrap();
        assert!(is_only_python3(&folders, 2, true));
        assert!(!is_only_python3(&folders, 1, true), "it is not in PATH, so the shell's is not known");
        fs::write(folders[0].join("python"), "").unwrap();
        assert!(!is_only_python3(&folders, 2, true));
    }

    #[test]
    fn what_was_refused_here_is_not_told_twice() {
        let known = ["- On this computer `python ...` was refused, and `python3 ...` worked.", "- Refused here: `sed -i s/a/b/ x` said \"no\"."];
        assert_eq!(facts(&known.map(str::to_owned)), Vec::<String>::new());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_first_program_in_the_path_is_the_one_told_about() {
        assert_eq!(found(&["/nowhere".into(), "/usr/bin".into()], "sed"), Some("/usr/bin/sed".into()));
    }
}
