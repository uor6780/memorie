//! Whether a check that passed includes another one that failed. Anything not understood does not count.

use crate::place::Check;
use std::{collections::BTreeSet, fs, path::Path};

/// Whether `pass` proves that everything `failed` checks is fine now.
pub(crate) fn covers(pass: &Check, failed: &Check) -> bool {
    let Some(folder) = pass.folder.as_deref().filter(|_| pass.folder == failed.folder) else { return false };
    pass.words == failed.words || includes(&pass.words, &failed.words, folder).unwrap_or(false)
}

/// Whether the error of a file cannot come from this check: a plain build does not read the tests.
pub(crate) fn ignores(check: &Check, path: Option<&str>) -> bool {
    let is_test = path.is_some_and(|path| path.ends_with(".rs") && (path.starts_with("tests/") || path.contains("/tests/")));
    is_test
        && matches!(check.words.get(..2), Some([tool, verb]) if tool == "cargo" && matches!(verb.as_str(), "build" | "b" | "run"))
        && !check.words.iter().any(|word| matches!(word.as_str(), "--tests" | "--test" | "--all-targets"))
}

fn includes(pass: &[String], failed: &[String], folder: &Path) -> Option<bool> {
    if pass.iter().chain(failed).any(|word| word.contains(['$', '`'])) {
        return None;
    }
    let (tool, pass_args) = pass.split_first()?;
    let failed_args = failed.strip_prefix(std::slice::from_ref(tool))?;
    match tool.as_str() {
        "cargo" => {
            let (pass, failed) = (Cargo::read(pass_args)?, Cargo::read(failed_args)?);
            let has_packages = pass.workspace
                || !failed.workspace
                    && pass.packages.is_empty() == failed.packages.is_empty()
                    && failed.packages.is_subset(&pass.packages);
            Some(pass.reaches(&failed) && pass.setup == failed.setup && has_packages)
        }
        "pytest" => {
            let (pass, failed) = (pytest(pass_args)?, pytest(failed_args)?);
            let is_inside = |path: &String| {
                Path::new(path).is_relative() && !path.starts_with("..")
                    && (pass.paths.is_empty() || pass.paths.iter().any(|dir| Path::new(path).starts_with(dir)))
            };
            let is_whole = pass.paths.is_empty() || !failed.paths.is_empty();
            Some(!pass.is_partial && is_whole && failed.paths.iter().all(is_inside) && !pytest_is_narrowed(folder))
        }
        "go" => {
            let (pass, failed) = (go(pass_args)?, go(failed_args)?);
            let is_here = |path: &String| path == "." || path.starts_with("./");
            Some(!pass.is_partial && pass.paths == ["./..."] && failed.paths.iter().all(is_here))
        }
        "vitest" | "jest" => {
            let skip = |args: &[String]| args.iter().filter(|arg| *arg != "run").cloned().collect::<Vec<_>>();
            Some(skip(pass_args).is_empty() && by_name(&skip(failed_args)))
        }
        "node" => {
            let rest: Vec<String> =
                failed_args.iter().filter(|arg| !arg.starts_with("--test-name-pattern=")).cloned().collect();
            Some(pass_args == ["--test"] && by_name(rest.strip_prefix(pass_args)?))
        }
        "npm" | "pnpm" | "yarn" | "bun" => {
            let script = pass.last()?;
            let is_test = ["test", "unit", "e2e", "spec"].iter().any(|word| script.contains(word));
            let is_plain = pass_args.len() == 1 || pass_args.len() == 2 && pass_args[0] == "run";
            Some(is_test && is_plain && by_name(failed.strip_prefix(pass)?))
        }
        _ => None,
    }
}

/// Only names of files and tests, which choose some of them.
fn by_name(args: &[String]) -> bool {
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-t" | "--testNamePattern" => _ = args.next(),
            "--" => {}
            _ if arg.starts_with('-') => return false,
            _ => {}
        }
    }
    true
}

#[derive(Default)]
pub(crate) struct Cargo {
    verb: String,
    /// For the verbs that only compile: `--all-targets`, `--tests` and the like. Without any, the library and programs.
    targets: BTreeSet<String>,
    /// What clippy is told about its lints.
    lints: Vec<String>,
    pub workspace: bool,
    pub packages: BTreeSet<String>,
    /// Features, profile and the like: with others, other code is tested.
    pub setup: BTreeSet<String>,
    pub is_partial: bool,
    pub is_excluding: bool,
    /// For `test`: the `--test` files, the names that choose tests, and whether something else narrows them.
    files: BTreeSet<String>,
    names: Vec<String>,
    is_exact: bool,
    is_narrowed: bool,
}

impl Cargo {
    pub fn of(check: &Check) -> Option<Self> {
        let (tool, args) = check.words.split_first()?;
        let is_plain = tool == "cargo" && !args.iter().any(|word| word.contains(['$', '`']));
        if is_plain { Self::read(args) } else { None }
    }

    pub fn is_test(&self) -> bool {
        self.verb == "test"
    }

    /// Whether every target of its packages is compiled, tests included. Names choose what runs, not what compiles.
    pub fn compiles_everything(&self) -> bool {
        if self.is_test() { self.files.is_empty() && !self.is_narrowed } else { self.targets.contains("--all-targets") }
    }

    /// Whether a run of part of the tests has the test `name` of the file `path`, in the package at `folder`.
    pub fn runs(&self, name: &str, path: &str, folder: &Path) -> bool {
        let in_file = self.files.is_empty()
            || self.files.iter().any(|file| Path::new(path) == folder.join("tests").join(format!("{file}.rs")));
        let is_chosen = self.names.is_empty()
            || self.names.iter().any(|part| if self.is_exact { part == name } else { name.contains(part.as_str()) });
        !self.is_narrowed && !self.is_excluding && in_file && is_chosen
    }

    /// Whether it compiles, checks or runs everything that `failed` does. A lint that one run forbids may be a plain
    /// warning in another, so those have to be the same.
    fn reaches(&self, failed: &Self) -> bool {
        if self.verb == "test" || failed.verb == "test" {
            return self.verb == failed.verb && !self.is_partial;
        }
        let has_targets = self.targets == failed.targets || self.targets.contains("--all-targets");
        // Clippy checks first, and then adds its lints. A build also has to link.
        let has_verb = self.verb == failed.verb && self.lints == failed.lints || failed.verb == "check" && self.verb != "check";
        !self.is_partial && has_targets && has_verb
    }

    fn read(args: &[String]) -> Option<Self> {
        let mut found = Self::default();
        let mut is_test = false;
        let mut is_compile = false;
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let (option, value) = match arg.split_once('=') {
                Some((option, value)) if arg.starts_with("--") => (option, Some(value.to_owned())),
                _ => (arg.as_str(), None),
            };
            let mut value = || value.clone().or_else(|| args.next().cloned());
            match option {
                "test" | "t" if found.verb.is_empty() => (is_test, found.verb) = (true, "test".into()),
                "check" | "c" | "build" | "b" | "clippy" if found.verb.is_empty() => {
                    is_compile = true;
                    found.verb = match option { "c" => "check", "b" => "build", verb => verb }.into();
                }
                "--no-run" if is_test => (found.is_partial, found.is_narrowed) = (true, true),
                "--all-targets" | "--lib" | "--bins" | "--tests" | "--examples" | "--benches" if is_compile => {
                    found.targets.insert(option.into());
                }
                "--test" | "--bin" | "--example" | "--bench" if is_compile => {
                    found.targets.insert(format!("{option}={}", value()?));
                }
                "--no-fail-fast" | "--locked" | "--offline" | "--frozen" => {}
                "-j" | "--jobs" | "--target-dir" | "--message-format" => _ = value()?,
                "--workspace" | "--all" => found.workspace = true,
                "-p" | "--package" => _ = found.packages.insert(value()?),
                "--test" => {
                    found.files.insert(value()?);
                    found.is_partial = true;
                }
                "--exclude" => {
                    value()?;
                    (found.is_partial, found.is_excluding) = (true, true);
                }
                "--bin" => {
                    value()?;
                    (found.is_partial, found.is_narrowed) = (true, true);
                }
                "--lib" | "--bins" | "--tests" | "--doc" => (found.is_partial, found.is_narrowed) = (true, true),
                "--release" | "-r" => _ = found.setup.insert("--release".into()),
                "--all-features" | "--no-default-features" => _ = found.setup.insert(option.into()),
                "--features" | "-F" | "--profile" | "--target" | "--config" => {
                    found.setup.insert(format!("{option}={}", value()?));
                }
                _ if option.starts_with('+') && found.verb.is_empty() => _ = found.setup.insert(option.into()),
                "--" => break,
                _ if option.starts_with('-') || !is_test => return None,
                name => {
                    found.names.push(name.to_owned());
                    found.is_partial = true;
                }
            }
        }
        if is_compile {
            found.lints = args.cloned().collect();
            return Some(found);
        }
        // What is left goes to the test program.
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--show-output" => {}
                "--test-threads" => _ = args.next()?,
                _ if arg.starts_with("--test-threads=") => {}
                "--exact" => (found.is_partial, found.is_exact) = (true, true),
                "--skip" => {
                    args.next()?;
                    (found.is_partial, found.is_narrowed) = (true, true);
                }
                _ if arg.starts_with('-') => return None,
                name => {
                    found.names.push(name.to_owned());
                    found.is_partial = true;
                }
            }
        }
        is_test.then_some(found)
    }
}

#[derive(Default)]
struct Chosen {
    paths: Vec<String>,
    is_partial: bool,
}

fn pytest(args: &[String]) -> Option<Chosen> {
    let mut found = Chosen::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-x" | "-s" | "-l" | "--exitfirst" | "--no-header" | "--ff" | "--failed-first" => {}
            "-n" | "--maxfail" | "--tb" => _ = args.next()?,
            _ if ["-r", "--maxfail=", "--durations="].iter().any(|start| arg.starts_with(start)) => {}
            "--lf" | "--last-failed" | "--sw" => found.is_partial = true,
            "-k" | "-m" => {
                args.next()?;
                found.is_partial = true;
            }
            _ if arg.starts_with('-') => return None,
            _ => found.paths.push(arg.trim_start_matches("./").trim_end_matches('/').replacen("::", "/", 1)),
        }
    }
    Some(found)
}

/// Whether the project's own settings may leave tests out of a run without options.
fn pytest_is_narrowed(folder: &Path) -> bool {
    ["pyproject.toml", "pytest.ini", ".pytest.ini", "tox.ini", "setup.cfg"].iter().any(|name| {
        fs::read_to_string(folder.join(name)).is_ok_and(|text| {
            ["testpaths", "addopts", "norecursedirs", "python_files"].iter().any(|option| text.contains(option))
        })
    })
}

fn go(args: &[String]) -> Option<Chosen> {
    let mut found = Chosen::default();
    let mut args = args.strip_prefix(&["test".to_owned()])?.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-failfast" => {}
            "-count" | "-timeout" => _ = args.next()?,
            "-run" => {
                args.next()?;
                found.is_partial = true;
            }
            _ if arg.starts_with("-count=") || arg.starts_with("-timeout=") => {}
            _ if arg.starts_with("-run=") => found.is_partial = true,
            _ if arg.starts_with('-') => return None,
            _ => found.paths.push(arg.clone()),
        }
    }
    Some(found)
}
