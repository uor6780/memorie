//! What a command line proves about each check in it, and whether that settles an error. Nothing is guessed: without
//! a proof the error stays open.

use crate::{
    command::{self, Operator, Segment},
    place::{self, Check},
    suite::{self, Cargo},
};
use regex::{Regex, RegexBuilder};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};
use store::ErrorRow;

macro_rules! patterns {
    ($($name:ident = $pattern:expr;)*) => {
        $(static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).unwrap());)*
    };
}

patterns! {
    // Only a part of the output arrived, or the command has not finished.
    CUT = r"(?i)output too large|\btruncated\b|running in (?:the )?background|moved to (?:the )?background|timed out|exit code:? (?:124|1[34]\d)\b";
    // Stricter than what decides a whole run, because lines may carry the number that `grep -n` adds.
    TROUBLE = r"FAILED|panicked at|\berror(?:\[E\d+\])?:|could not compile|\b[1-9]\d* (?:tests? )?failed\b|(?m)\b(?:Killed|Terminated|Interrupted)\b|command not found";
    TESTS_PASSED = r"(?m)^\W*(?:\d+[:-])?test result: ok\. |^\W*[1-9]\d* passed,? 0 failed\b";
    FINISHED = r"(?m)^\s*(?:\d+[:-])?\s*Finished .*(?:target|profile)";
    TESTS_RAN = r"(?m)^\s*(?:\d+[:-])?(?:test result: |test \S+ \.\.\. |---- \S+ stdout ----)";
    RESULT_FAILED = r"(?m)^\s*(?:\d+[:-])?test result: FAILED\. \d+ passed; (\d+) failed";
    TARGETS_FAILED = r"(?m)^\s*(?:\d+[:-])?error: (\d+) targets? failed";
    TEST_FAILED = r"(?m)^\s*(?:\d+[:-])?test (\S+)(?: - should panic)? \.\.\. FAILED";
    TEST_PRINTED = r"(?m)^\s*(?:\d+[:-])?---- (\S+) stdout ----";
    TEST_PANICKED = r"(?m)^\s*(?:\d+[:-])?thread '([^']+)'(?: \(\d+\))? panicked at";
    SHELL_SENT = r"\)\s*(?:[1&]?>|2>[^&])";
    PACKAGE_NAME = r#"(?s)\[package\][^\[]*?\bname\s*=\s*"([^"]+)""#;
    RUST_CODE = r"^\[E\d{4}\] ";
    RUST_TEST = r"^((?:\w+::)*\w+): ";
    OTHER_CODE = r"--release|--features|-F\b|--all-features|--no-default-features|--profile|--target\b|--config|RUSTFLAGS|cargo '?\+";
    CARGO_START = r"^error: failed to (?:load|parse|read) (?:the )?manifest";
}

/// What has to be seen when a cargo command fails, whatever the filter lets through.
const CARGO_FAILS: [&str; 4] = [
    "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s",
    "error: test failed, to rerun pass `-p app --lib`",
    "error: 1 target failed:",
    "error: could not compile `app` (lib) due to 1 previous error",
];

pub(crate) enum Level {
    Passed,
    /// It failed, and these are all the tests that did.
    Except(Vec<String>),
    /// Everything it covers compiled; what the tests said is not known.
    Compiled,
}

pub(crate) struct Proof {
    pub check: Check,
    pub level: Level,
}

/// Whether some output is missing, so that "no failure seen" proves nothing.
pub(crate) fn is_cut(out: &str) -> bool {
    // A long output holds many words; the notices of the agents stand at one of its ends.
    let edge = |text: &str| CUT.is_match(text);
    let (first, last) = (floor(out, 400), out.len() - floor_back(out, 400));
    edge(&out[..first]) || edge(&out[last..])
}

fn floor(text: &str, max: usize) -> usize {
    text.char_indices().map(|(at, _)| at).chain([text.len()]).take_while(|at| *at <= max).last().unwrap_or(0)
}

fn floor_back(text: &str, max: usize) -> usize {
    (0..=max.min(text.len())).rev().find(|size| text.is_char_boundary(text.len() - size)).unwrap_or(0)
}

/// Every check that a line which passed as a whole ran.
pub(crate) fn all_passed(cmd: &str, start: &Path) -> Vec<Proof> {
    place::checks(cmd, start).into_iter().map(|check| Proof { check, level: Level::Passed }).collect()
}

/// What the output proves about each check, for a line whose result as a whole is not known.
pub(crate) fn of_output(cmd: &str, start: &Path, out: &str) -> Vec<Proof> {
    if is_cut(out) {
        return Vec::new();
    }
    let parts = command::segments(cmd);
    let main: Vec<usize> = (0..parts.len()).filter(|at| command::is_main(&parts[*at])).collect();
    let checks = place::checks(cmd, start);
    if main.len() != checks.len() {
        return Vec::new();
    }
    let is_cargo = |part: &Segment| {
        part.words.iter().any(|word| word == "cargo" || word.ends_with("/cargo") || word.ends_with("$(cargo"))
            && !part.words.iter().any(|word| matches!(word.as_str(), "fmt" | "metadata"))
    };
    let cargos = parts.iter().filter(|part| is_cargo(part)).count();
    let tests = parts.iter().filter(|part| is_cargo(part) && part.words.iter().any(|word| matches!(word.as_str(), "test" | "t" | "nextest"))).count();
    let mut found = Vec::new();
    for (at, check) in main.into_iter().zip(checks) {
        if !check.is_check || at > 0 && parts[at - 1].then == Operator::Or || parts[at].then == Operator::Background {
            continue;
        }
        if exit_shown(&parts, at, out) == Some(0) {
            found.push(Proof { check, level: Level::Passed });
            continue;
        }
        let Some(cargo) = Cargo::of(&check) else { continue };
        let is_limited = parts[at].words.iter().any(|word| word.ends_with("timeout"));
        if is_limited || SHELL_SENT.is_match(cmd) || !shows_failure(&parts, at) {
            continue;
        }
        let is_clean = !TROUBLE.is_match(out);
        let level = if cargo.is_test() {
            if tests != 1 {
                continue;
            } else if is_clean && TESTS_PASSED.is_match(out) {
                Level::Passed
            } else if let Some(failed) = failed_tests(out).filter(|_| check.words.iter().any(|word| word == "--no-fail-fast")) {
                Level::Except(failed)
            } else if TESTS_RAN.is_match(out) {
                Level::Compiled
            } else {
                continue;
            }
        } else if is_clean && FINISHED.find_iter(out).count() >= cargos {
            Level::Passed
        } else {
            continue;
        };
        found.push(Proof { check, level });
    }
    found
}

/// The names of all the tests that failed, or `None` when some may be missing from the output.
fn failed_tests(out: &str) -> Option<Vec<String>> {
    let suites = RESULT_FAILED.captures_iter(out).filter_map(|found| found[1].parse::<usize>().ok()).collect::<Vec<_>>();
    let mut ends = TARGETS_FAILED.captures_iter(out);
    let targets: usize = ends.next()?[1].parse().ok()?;
    if ends.next().is_some() || targets != suites.len() {
        return None;
    }
    let total: usize = suites.iter().sum();
    [&*TEST_FAILED, &*TEST_PRINTED, &*TEST_PANICKED].into_iter().find_map(|line| {
        let names: Vec<String> = line.captures_iter(out).map(|found| found[1].to_owned()).collect();
        let is_named = names.iter().all(|name| name != "<unnamed>" && name != "main");
        (names.len() == total && is_named).then_some(names)
    })
}

/// The exit status that `check; echo "exit $?"` printed.
fn exit_shown(parts: &[Segment], at: usize, out: &str) -> Option<i32> {
    let template = |part: &Segment| {
        let (name, args) = part.words.split_first()?;
        let end = args.iter().position(|word| word.contains('>')).unwrap_or(args.len());
        let text = args[..end].join(" ");
        let (before, after) = text.split_once("$?")?;
        let is_plain = !before.contains(['$', '`', '\\']) && !after.contains(['$', '`', '\\']);
        let says = before.chars().chain(after.chars()).any(char::is_alphabetic);
        (name == "echo" && is_plain && says).then(|| (before.trim().to_owned(), after.trim().to_owned()))
    };
    if parts[at].then != Operator::Sequence {
        return None;
    }
    let mine = template(parts.get(at + 1)?)?;
    let same: Vec<usize> = (0..parts.len()).filter(|other| template(&parts[*other]).as_ref() == Some(&mine)).collect();
    let line = Regex::new(&format!(r"(?m)^\s*(?:\d+[:-])?{}\s*(\d+)\s*{}\s*$", regex::escape(&mine.0), regex::escape(&mine.1))).ok()?;
    let shown: Vec<i32> = line.captures_iter(out).filter_map(|found| found[1].parse().ok()).collect();
    let place = same.iter().position(|other| *other == at + 1)?;
    (shown.len() == same.len()).then(|| shown[place])
}

/// Whether a failure of the cargo command would be seen: what it prints is shown, directly or later from a file or a
/// variable, by programs that let the lines of a failure through.
fn shows_failure(parts: &[Segment], at: usize) -> bool {
    let part = &parts[at];
    // `{ ...; } > log`: where the group sends its output is said after it.
    if parts[at..].iter().any(|part| part.words.first().is_some_and(|word| word == "}") && part.words.iter().any(|word| word.contains('>'))) {
        return false;
    }
    let Some(file) = sent_to(&part.words) else { return false };
    let variable = part.words.iter().find_map(|word| {
        let (name, value) = word.split_once('=')?;
        (value.starts_with("$(") && !value.contains(')')).then_some(name)
    });
    let chain = |from: usize| {
        let count = parts[from..].iter().take_while(|part| part.then == Operator::Pipe).count();
        from..(from + count + 1).min(parts.len())
    };
    let chains: Vec<Vec<&Segment>> = match (file, variable) {
        (Some(_), Some(_)) => return false,
        (None, None) => {
            let after = chain(at);
            vec![parts[after.start + 1..after.end].iter().collect()]
        }
        (Some(file), None) => (at + 1..parts.len())
            .filter(|next| parts[*next].words.iter().skip(1).any(|word| *word == file))
            .map(|next| parts[chain(next)].iter().collect())
            .collect(),
        (None, Some(name)) => {
            let uses = [format!("${name}"), format!("${{{name}}}")];
            (at + 1..parts.len())
                .filter(|next| parts[*next].words.iter().skip(1).any(|word| uses.contains(&word.trim_start_matches("<<<").to_owned())))
                .map(|next| parts[chain(next)].iter().collect())
                .collect()
        }
    };
    CARGO_FAILS.iter().all(|line| chains.iter().any(|chain| chain.iter().all(|stage| lets_through(&stage.words, line))))
}

/// Whether a cargo command keeps its output in a variable that then shows less than a failure would need.
pub(crate) fn hides(parts: &[Segment]) -> bool {
    (0..parts.len()).any(|at| {
        let words = &parts[at].words;
        let is_kept = words.iter().any(|word| word.contains("=$(") && !word.contains(')'));
        is_kept && command::is_main(&parts[at]) && words.iter().any(|word| word.ends_with("cargo")) && !shows_failure(parts, at)
    })
}

/// The file that gets the output, `Some(None)` when it is shown, or `None` when part of it is lost.
fn sent_to(words: &[String]) -> Option<Option<String>> {
    let mut file = None;
    let mut words = words.iter();
    while let Some(word) = words.next() {
        let Some(at) = word.find('>').filter(|at| word[..*at].chars().all(|c| c.is_ascii_digit() || c == '&')) else { continue };
        if word.trim_end_matches(')') == "2>&1" {
            continue;
        }
        let (stream, rest) = word.split_at(at);
        let target = rest.trim_start_matches(['>', '|']);
        let target = if target.is_empty() { words.next()?.clone() } else { target.to_owned() };
        if stream == "2" || target.starts_with(['&', '/']) && target.starts_with("/dev/") || target.starts_with('&') || file.is_some() {
            return None;
        }
        file = Some(target);
    }
    Some(file)
}

fn lets_through(words: &[String], line: &str) -> bool {
    let Some((name, args)) = words.split_first() else { return false };
    let is_sent = args.iter().any(|word| word.contains('>') && !matches!(word.as_str(), "2>&1" | "2>/dev/null"));
    if is_sent {
        return false;
    }
    match name.as_str() {
        "cat" | "echo" => true,
        "tee" => true,
        "tail" => {
            let count = args.iter().find_map(|arg| arg.trim_start_matches("-n").trim_start_matches('-').parse::<i64>().ok());
            !args.iter().any(|arg| arg.starts_with('+') || arg.starts_with("-c") || arg.contains("n+")) && count.is_none_or(|count| count >= 3)
        }
        "grep" | "egrep" => grep_shows(name == "egrep", args, line).unwrap_or(false),
        _ => false,
    }
}

fn grep_shows(mut is_extended: bool, args: &[String], line: &str) -> Option<bool> {
    let mut ignores_case = false;
    let mut patterns = Vec::new();
    let mut args = args.iter();
    let mut files = 0;
    while let Some(arg) = args.next() {
        if let Some(letters) = arg.strip_prefix('-').filter(|letters| !letters.is_empty()) {
            let mut letters = letters.chars();
            while let Some(letter) = letters.next() {
                match letter {
                    'E' => is_extended = true,
                    'i' => ignores_case = true,
                    'n' | 'h' | 'a' | 's' => {}
                    'A' | 'B' | 'C' => {
                        if letters.as_str().is_empty() {
                            args.next()?;
                        }
                        break;
                    }
                    'e' if letters.as_str().is_empty() => {
                        patterns.push(args.next()?);
                        break;
                    }
                    _ => return None,
                }
            }
        } else if arg.contains('>') {
        } else if patterns.is_empty() {
            patterns.push(arg);
        } else {
            files += 1;
        }
    }
    // With several files each line starts with a name.
    if files > 1 || patterns.is_empty() {
        return None;
    }
    let shows = |pattern: &String| {
        let pattern = if is_extended {
            pattern.clone()
        } else if pattern.replace("\\|", "").contains(['|', '(', ')', '{', '+', '?']) {
            return None;
        } else {
            pattern.replace("\\|", "|")
        };
        Some(RegexBuilder::new(&pattern).case_insensitive(ignores_case).build().ok()?.is_match(line))
    };
    patterns.into_iter().map(shows).try_fold(false, |any, one| Some(any | one?))
}

/// Why `error` is gone, when what these checks proved after it was seen shows that.
pub(crate) fn settles(proofs: &[Proof], root: &Path, error: &ErrorRow) -> Option<String> {
    let mut failed = place::checks(&error.command, root);
    let is_done = |failed: &Check| {
        proofs.iter().find(|proof| matches!(proof.level, Level::Passed) && suite::covers(&proof.check, failed))
    };
    failed.retain(|check| !suite::ignores(check, error.path.as_deref()));
    if !failed.is_empty() && failed.iter().all(|check| is_done(check).is_some()) {
        return Some(format!("{} passed", name(&is_done(&failed[0])?.check)));
    }
    proofs.iter().find_map(|proof| {
        let pass = Cargo::of(&proof.check)?;
        let folder = proof.check.folder.as_deref()?;
        let same_folder = |check: &&Check| check.folder.as_deref() == Some(folder);
        if CARGO_START.is_match(&error.message) && error.path.is_none() {
            let is_same = failed.iter().filter(|check| check.words.first().is_some_and(|word| word == "cargo")).all(|check| same_folder(&check));
            return is_same.then(|| format!("{} read every manifest", name(&proof.check)));
        }
        let path = error.path.as_deref().filter(|path| path.ends_with(".rs"))?;
        let is_code = RUST_CODE.is_match(&error.message);
        // Which of the checks of its line may have given this error, and with which features.
        let mut sources = 0;
        for check in failed.iter().filter(|check| check.words.first().is_some_and(|word| word == "cargo")) {
            let source = Cargo::of(check)?;
            if is_code || source.is_test() && !check.words.iter().any(|word| word == "--no-run") {
                if !same_folder(&check) || source.setup != pass.setup {
                    return None;
                }
                sources += 1;
            }
        }
        // Written in a way that is not read, such as inside `{ }`: then nothing in it may change what is compiled.
        let is_plain = || is_code && pass.setup.is_empty() && error.command.contains("cargo") && !OTHER_CODE.is_match(&error.command);
        if sources == 0 && !is_plain() {
            return None;
        }
        let package = Package::of(root, path);
        let has_package = package.as_ref().is_some_and(|package| package.is_in(&pass, folder));
        let is_everything = pass.workspace && !pass.is_excluding && !excludes(folder);
        if is_code {
            let compiled = pass.compiles_everything() && (is_everything || has_package);
            return compiled.then(|| format!("{path} compiled in {}", name(&proof.check)));
        }
        let test = rust_test(error);
        if !pass.is_test() || test.is_none() && !error.message.starts_with("<unnamed>: ") {
            return None;
        }
        // The panic may be in a file of another package than the test.
        let short = test.map(|test| test.rsplit("::").next().unwrap_or(test));
        let is_here = || short.is_some_and(|short| fs::read_to_string(root.join(path)).is_ok_and(|text| has_function(&text, "fn", short)));
        let runs_it = !pass.is_partial && is_everything
            || has_package && is_here() && (!pass.is_partial || pass.runs(test?, path, package.as_ref()?.folder.strip_prefix(root).ok()?));
        if !runs_it {
            return None;
        }
        match &proof.level {
            Level::Passed => Some(format!("{} passed", name(&proof.check))),
            Level::Except(names) if test.is_some_and(|test| !names.iter().any(|name| name.rsplit("::").next() == test.rsplit("::").next())) => {
                Some(format!("the test passed in {}", name(&proof.check)))
            }
            _ => None,
        }
    })
}

fn name(check: &Check) -> String {
    format!("`{}`", crate::shorten(&command::visible_words(&check.words).join(" "), 120))
}

/// The name of the Rust test that failed.
pub(crate) fn rust_test(error: &ErrorRow) -> Option<&str> {
    let is_rust = error.path.as_deref().is_some_and(|path| path.ends_with(".rs"));
    let test = RUST_TEST.captures(&error.message)?.get(1)?.as_str();
    let from_test = place::checks(&error.command, Path::new("/")).iter().any(|check| Cargo::of(check).is_some_and(|cargo| cargo.is_test()));
    (is_rust && test != "main" && from_test).then_some(test)
}

/// A failed test proves that everything its command covers compiled, because cargo compiles it all first.
pub(crate) fn of_failed_test(root: &Path, error: &ErrorRow) -> Option<Proof> {
    rust_test(error)?;
    let mut checks = place::checks(&error.command, root);
    checks.retain(|check| Cargo::of(check).is_some_and(|cargo| cargo.is_test()));
    let [check] = <[Check; 1]>::try_from(checks).ok()?;
    let mentions = command::segments(&error.command).iter().filter(|part| part.words.iter().any(|word| word == "nextest" || word == "test")).count();
    (mentions == 1).then_some(Proof { check, level: Level::Compiled })
}

pub(crate) fn has_function(text: &str, keyword: &str, name: &str) -> bool {
    Regex::new(&format!(r"\b{keyword}\s+{}\b", regex::escape(name))).is_ok_and(|find| find.is_match(text))
}

/// A workspace may leave folders out, and then `--workspace` does not say what it covers.
fn excludes(folder: &Path) -> bool {
    fs::read_to_string(folder.join("Cargo.toml")).is_ok_and(|text| text.lines().any(|line| line.trim_start().starts_with("exclude")))
}

struct Package {
    name: String,
    folder: PathBuf,
    has_workspace: bool,
}

impl Package {
    fn of(root: &Path, path: &str) -> Option<Self> {
        let file = root.join(path);
        file.ancestors().skip(1).take_while(|folder| folder.starts_with(root)).find_map(|folder| {
            let text = fs::read_to_string(folder.join("Cargo.toml")).ok()?;
            Some(Self { name: PACKAGE_NAME.captures(&text)?[1].to_owned(), folder: folder.to_owned(), has_workspace: text.contains("[workspace") })
        })
    }

    fn is_in(&self, pass: &Cargo, folder: &Path) -> bool {
        if pass.is_excluding {
            false
        } else if !pass.packages.is_empty() {
            pass.packages.contains(&self.name)
        } else if folder == self.folder {
            true
        } else {
            let text = fs::read_to_string(folder.join("Cargo.toml")).unwrap_or_default();
            let is_all = pass.workspace || !text.contains("[package]") && !text.contains("default-members");
            is_all && text.contains("[workspace") && !excludes(folder) && !self.has_workspace && self.folder.starts_with(folder)
        }
    }
}
