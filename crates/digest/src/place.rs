//! Where the checks of a command line run, and which project that folder belongs to.

use crate::command::{self, Operator, Segment};
use std::{
    collections::HashMap,
    env, fs,
    path::{Component, Path, PathBuf},
};
use store::registry;

/// One check or program of a command line.
pub(crate) struct Check {
    /// What is run, without the options that do not change it.
    pub words: Vec<String>,
    /// `None` when the command does not say it, as in `cd "$(mktemp -d)"`.
    pub folder: Option<PathBuf>,
    pub is_check: bool,
}

/// The checks and programs of `cmd`, when the shell starts in `start`.
pub(crate) fn checks(cmd: &str, start: &Path) -> Vec<Check> {
    let mut shell = Shell { folder: Some(start.to_owned()), before: None, pushed: Vec::new(), values: HashMap::new() };
    let mut outer = Vec::new();
    let mut found = Vec::new();
    let mut previous = Operator::Sequence;
    for part in command::segments(cmd) {
        for _ in 0..part.enters {
            outer.push((shell.folder.clone(), shell.values.clone()));
        }
        if command::is_main(&part) {
            let mut words = command::target_words(&part.words);
            let folder = shell.folder_of(&mut words);
            found.push(Check { words, folder: folder.map(|folder| real(&folder)), is_check: command::check_words(&part.words) });
        } else {
            shell.follow(&part, previous);
        }
        for _ in 0..part.leaves {
            if let Some((folder, values)) = outer.pop() {
                (shell.folder, shell.values) = (folder, values);
            }
        }
        previous = part.then;
    }
    found
}

/// The known projects where `cmd` checks something, or runs a program when it checks nothing. `None` stands for a
/// folder that is not in a known project, or that the command does not say. `own` counts as known.
pub fn homes(cmd: &str, start: &Path, own: &Path) -> Vec<Option<PathBuf>> {
    let all = checks(cmd, start);
    let has_check = all.iter().any(|check| check.is_check);
    let mut homes: Vec<Option<PathBuf>> = Vec::new();
    for check in all.iter().filter(|check| check.is_check == has_check) {
        let home = check.folder.as_deref().and_then(|folder| project_of(folder, own));
        if !homes.contains(&home) {
            homes.push(home);
        }
    }
    homes
}

fn project_of(folder: &Path, own: &Path) -> Option<PathBuf> {
    let is_inside = folder.starts_with(own);
    match registry::project_above(folder) {
        None => is_inside.then(|| own.to_owned()),
        // A submodule is part of the project around it, but a separate checkout is not.
        Some(root) if is_inside && (own.starts_with(&root) || is_submodule(&root)) => Some(own.to_owned()),
        Some(root) => (root == own || registry::list().is_ok_and(|known| known.iter().any(|project| project.root == root)))
            .then_some(root),
    }
}

fn is_submodule(root: &Path) -> bool {
    fs::read_to_string(root.join(".git")).is_ok_and(|text| text.contains("/modules/"))
}

/// Enough of a shell to follow `cd`. Quotes are gone by now, so `'$HOME/x'` counts as `"$HOME/x"`.
struct Shell {
    folder: Option<PathBuf>,
    before: Option<PathBuf>,
    pushed: Vec<Option<PathBuf>>,
    /// Variables set in the line; `None` when the value is not known.
    values: HashMap<String, Option<String>>,
}

impl Shell {
    fn follow(&mut self, part: &Segment, previous: Operator) {
        let mut words = &part.words[..];
        while let [first, rest @ ..] = words
            && matches!(first.as_str(), "do" | "then" | "else" | "{" | "!" | "builtin" | "command" | "export" | "local")
        {
            words = rest;
        }
        let Some((name, args)) = words.split_first() else { return };
        match name.as_str() {
            "for" | "read" => {
                if let Some(name) = args.iter().find(|word| !word.starts_with('-')) {
                    self.values.insert(name.clone(), None);
                }
            }
            "popd" => self.go(self.pushed.last().cloned().flatten(), true),
            "cd" | "pushd" => {
                // In `cd a || cd b` the second one only counts without the first.
                if previous == Operator::Or && self.folder.as_deref().is_some_and(Path::is_dir) {
                    return;
                }
                let args: Vec<&str> =
                    args.iter().map(String::as_str).filter(|word| !matches!(*word, "-P" | "-L" | "--")).collect();
                if name == "pushd" {
                    self.pushed.push(self.folder.clone());
                }
                let next = match args.join(" ").as_str() {
                    "" => env::home_dir(),
                    "-" => self.before.clone(),
                    // An unquoted `$(...)` came apart at its spaces.
                    dir if args.len() == 1 || dir.starts_with("$(") => self.enter(dir),
                    _ => None,
                };
                self.go(next, false);
            }
            _ if command::is_variable(name) => {
                let whole = words.join(" ");
                if let Some((name, value)) = whole.split_once('=').filter(|(_, value)| value.starts_with("$(")) {
                    let value = self.expand(value);
                    self.values.insert(name.to_owned(), value);
                } else if words.iter().all(|word| command::is_variable(word)) {
                    for (name, value) in words.iter().filter_map(|word| word.split_once('=')) {
                        let value = self.expand(value);
                        self.values.insert(name.to_owned(), value);
                    }
                }
            }
            _ => {}
        }
    }

    fn go(&mut self, next: Option<PathBuf>, is_back: bool) {
        if is_back {
            self.pushed.pop();
        }
        self.before = std::mem::replace(&mut self.folder, next);
    }

    fn enter(&self, dir: &str) -> Option<PathBuf> {
        let dir = PathBuf::from(self.expand(dir)?);
        if dir.is_absolute() {
            return Some(dir);
        }
        let folder = self.folder.as_deref()?;
        let next = folder.join(&dir);
        // Agents may report the folder where the command ended, and then it is already in.
        Some(if !next.is_dir() && folder.ends_with(&dir) { folder.to_owned() } else { next })
    }

    /// The value of a word, or `None` when only the shell knows it.
    fn expand(&self, word: &str) -> Option<String> {
        let current = || self.folder.as_ref().map(|folder| folder.to_string_lossy().into_owned());
        match word {
            "$(pwd)" => return current(),
            "$(git rev-parse --show-toplevel)" => {
                return Some(store::find_root(self.folder.as_deref()?).to_string_lossy().into_owned());
            }
            _ => {}
        }
        let mut text = String::new();
        let mut rest = word;
        if let Some(after) = word.strip_prefix('~') {
            if !after.is_empty() && !after.starts_with('/') {
                return None;
            }
            text = env::home_dir()?.to_string_lossy().into_owned();
            rest = after;
        }
        while let Some((plain, after)) = rest.split_once('$') {
            text += plain;
            let (name, next) = match after.strip_prefix('{') {
                Some(inside) => inside.split_once('}')?,
                None => after.split_at(
                    after.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(after.len()),
                ),
            };
            if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                return None;
            }
            text += &match self.values.get(name) {
                Some(value) => value.clone()?,
                None if name == "PWD" => current()?,
                None if name == "HOME" => env::home_dir()?.to_string_lossy().into_owned(),
                None => env::var(name).ok()?,
            };
            rest = next;
        }
        text += rest;
        (!text.contains(['`', '*', '?'])).then_some(text)
    }

    /// Where a check runs. Its own option for that, such as `--manifest-path`, leaves `words`.
    fn folder_of(&self, words: &mut Vec<String>) -> Option<PathBuf> {
        let options: &[&str] = match words.first().map(String::as_str) {
            Some("cargo") => &["--manifest-path", "-C"],
            Some("npm") => &["--prefix"],
            Some("pnpm") => &["-C", "--dir"],
            Some("yarn" | "bun") => &["--cwd"],
            Some("make" | "gmake" | "ninja" | "go") => &["-C"],
            _ => &[],
        };
        let end = words.iter().position(|word| word == "--").unwrap_or(words.len());
        let place = words[..end].iter().position(|word| {
            options.iter().any(|option| word == option || word.strip_prefix(option).is_some_and(|rest| rest.starts_with('=')))
        });
        let Some(at) = place else { return self.folder.clone() };
        let option = words.remove(at);
        let (option, value) = match option.split_once('=') {
            Some((option, value)) => (option.to_owned(), value.to_owned()),
            None if at < words.len() => (option, words.remove(at)),
            None => return None,
        };
        let path = self.expand(&value)?;
        if option == "--manifest-path" {
            let parent = Path::new(&path).parent()?;
            return Some(self.folder.as_deref()?.join(parent));
        }
        self.enter(&path)
    }
}

/// The folder with its links resolved. One that is gone keeps its name, without `.` and `..`.
fn real(folder: &Path) -> PathBuf {
    fs::canonicalize(folder).unwrap_or_else(|_| {
        let mut plain = PathBuf::new();
        for part in folder.components() {
            match part {
                Component::ParentDir => {
                    plain.pop();
                }
                Component::CurDir => {}
                part => plain.push(part),
            }
        }
        plain
    })
}
