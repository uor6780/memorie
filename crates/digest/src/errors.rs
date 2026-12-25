//! Finds errors in the output of compilers, linters and test runners.

use regex::Regex;
use std::{collections::HashSet, sync::LazyLock};

const MAX_ERRORS: usize = 50;
const MAX_MESSAGE: usize = 400;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Found {
    pub message: String,
    /// The part of the message that identifies the error, when values in it may change.
    pub key: Option<String>,
    pub path: Option<String>,
    pub line: Option<i64>,
}

macro_rules! patterns {
    ($($name:ident = $pattern:expr;)*) => {
        $(static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).unwrap());)*
    };
}

patterns! {
    RUSTC = r"^error(\[E\d+\])?: (.+)$";
    RUSTC_SUMMARY = r"^(?:could not compile|aborting due to|test failed, to rerun|\d+ targets? failed|process didn't exit|build failed|script )";
    RUSTC_AT = r"^\s*--> (.+?):(\d+)(?::\d+)?$";
    RUST_PANIC = r"^thread '([^']+)'(?: \(\d+\))? panicked at (.+?):(\d+):\d+:$";
    RUST_PANIC_OLD = r"^thread '([^']+)' panicked at '(.*)', (\S+?):(\d+):\d+$";
    TSC = r"^(\S.*?)(?:\((\d+),\d+\):|:(\d+):\d+ -) error (TS\d+): (.+)$";
    ESLINT = r"^\s+(\d+):\d+\s+(error|warning)\s+(.+)$";
    FILE_ONLY = r"^(?:[A-Za-z]:)?[^\s:()]+\.\w{1,6}$";
    PYTEST_SUMMARY = r"^(FAILED|ERROR) (\S+\.py)(::\S.*?)?(?: - (.+))?$";
    PYTEST_AT = r"^(\S+\.py):(\d+): (?:\w|$)";
    PYTEST_E = r"^E\s+(\w[\w.]*(?:Error|Exception|Failed|Exit)\b.*|assert .+)$";
    PY_FRAME = r#"^\s+File "([^"]+)", line (\d+)"#;
    PY_ERROR = r"^([A-Za-z_][\w.]*(?:Error|Exception|Interrupt|Exit|Warning))(?::\s?(.*))?$";
    JEST = r"^\s*● (.+)$";
    VITEST = r"^\s*FAIL\s+(\S+\.\w+)(?:\s+\[.*\])?(?: > (.+))?$";
    VITEST_AT = r"^\s*❯ (?:.* )?\(?([^\s()]+):(\d+):\d+\)?$";
    JS_FRAME = r"^\s+at (?:.*\()?(?:file://)?([^\s()]+?):(\d+):\d+\)?$";
    JS_ERROR = r"^(?:Uncaught )?((?:\w*Error|\w*Exception)(?: \[[\w-]+\])?: .+)$";
    NODE_TAP = r"^\s*not ok \d+ - (.+)$";
    NODE_SPEC = r"^test at (\S.*?):(\d+):\d+$";
    NODE_FIELD = r"^(\s+)(location|failureType|error|name): (.+)$";
    NODE_PLACE = r"^(?:file://)?(.+?):(\d+):\d+$";
    NODE_FRAME = r"^\s+(?:at )?(?:.*\()?(?:file://)?([^\s()]+?):(\d+):\d+\)?(?: \{)?$";
    NODE_TIME = r" \([\d.]+m?s\)$";
    NODE_THROWN = r"^(?:# )?(\w*Error)(?: \[\w+\])?: (.+)$";
    GO_FAIL = r"^\s*--- FAIL: (\S+)";
    GO_AT = r"^\s+(\S+\.go):(\d+): (.*)$";
    GO_BUILD = r"^(?:vet: )?(\S+\.go):(\d+)(?::\d+)?: (.+)$";
    GENERIC = r"^(\S[^:\n]*?\.\w{1,6}|[^\s:]*Makefile):(\d+)(?::\d+)?:? (?:(?i:fatal error|error|err)\b:?\s*(.+)|([A-Z]{1,4}\d{3,5}:? .+))$";
    RUFF_CODE = r"^([A-Z]{1,4}\d{3,4}) (?:\[\*\] )?(.+)$";
    PLAIN_ERROR = r"^(?:(?i:fatal|error)\b[:!]? .+|npm (?:ERR!|error) .+|\S*make(?:\[\d+\])?: \*\*\* .+|.{1,80}: (?i:error|command not found)\b.*)$";

    // The computer lacks the program that was called. Nothing in the project is wrong.
    MISSING_TOOL = concat!(
        r"^\S.{0,80}: command not found(?:: \S+)?$|^(?:\S*/)?(?:zsh|bash|sh|dash|env|make|\(eval\)):.* (?i:no such file or directory)(?:: \S+)?$",
        r"|^(?:\S*/)?(?:sh|dash): (?:\d+: )?\S+: not found$",
        r"|^error: .*\btoolchain\b.* (?:is )?not installed|^error: .+ is not installed for the toolchain|^error: no such command: "
    );
    // What a runner prints when a program it called failed.
    RUNNER_ERROR = r"^(?:npm (?:ERR!|error) |\S*make(?:\[\d+\])?: \*\*\* |error Command failed|error: script )";

    ADDRESS = r"0x[0-9a-fA-F]+";
    ANY_PATH = r"(?:[A-Za-z]:)?(?:[\w.@~-]*[/\\])+([\w.@-]+)";
    NUMBER = r"\b\d[\d.,:_]*(?:ns|us|µs|ms|s|m|h|KB|MB|GB)?\b";

    FAILURE = concat!(
        r"(?m)^\s*(?:test result: FAILED|error(?:\[E\d+\])?: |Error: |Traceback \(most recent|npm (?:ERR!|error)|\S*make(?:\[\d+\])?: \*\*\* |--- FAIL|FAIL(?:\s|$)|FAILED|(?:#|ℹ) (?:fail|cancelled) [1-9]|BUILD FAILED|\*\* (?:BUILD|TEST) FAILED|panic: |fatal error|Exit code:? [1-9]|ELIFECYCLE",
        r"|Tests:?\s+(?:\d+ \w+, )*\d+ failed|Test Files\s+\d+ failed|error Command failed|=+ .*\b[1-9]\d* (?:failed|errors?)\b.*=+$|[1-9]\d* failed\b)",
        r"|Found [1-9]\d* errors?\b|\([1-9]\d* errors?,|\berror TS\d+: |Command failed with exit code|command not found|exited \(?with (?:exit )?code [1-9]|^thread '.*panicked at ",
        r"|^\S+?:\d+(?::\d+)?: (?i:fatal error|error)\b|^\w*Error: .*\n\s+at "
    );
    SUCCESS = concat!(
        r"(?m)^\s*(?:test result: ok\.|Tests:?\s+(?:\d+ \w+, )*\d+ passed|=+ (?:.*, )?\d+ passed.*=+$|\d+ passed(?:,| in )|ok\s+\S+\s+(?:\(cached\)|[\d.]+s)|All checks passed!|Success: no issues found|(?:#|ℹ) pass [1-9]",
        r"|Found 0 errors|OK(?: \(.*\))?$|BUILD SUCCESS|\*\* (?:BUILD|TEST) SUCCEEDED|All matched files use Prettier)"
    );
    CARGO_FINISHED = r"(?m)^\s*Finished .*(?:target|profile)";
    NODE_TESTS = r"(?m)^(?:#|ℹ) tests \d+$";
    NODE_PASSED = r"(?m)^(?:#|ℹ) pass \d+$";
    NODE_NONE_FAILED = r"(?m)^(?:#|ℹ) fail 0$";
    UNITTEST_RAN = r"(?m)^Ran \d+ tests? in ";
    UNITTEST_OK = r"(?m)^OK(?: \(.*\))?$";
    // Its one line has every kind of result.
    PYTEST_PASSED = r"(?m)^(?:=+ )?\d+ passed(?:, \d+ (?:skipped|deselected|xfailed|xpassed|warnings?))* in [\d.]+s";
}

/// Reads the result from the output; `None` when the output does not prove it.
pub(crate) fn verdict(out: &str, compile_only: bool) -> Option<bool> {
    if FAILURE.is_match(out) {
        Some(false)
    } else if SUCCESS.is_match(out) || (compile_only && CARGO_FINISHED.is_match(out)) {
        Some(true)
    } else {
        None
    }
}

/// Whether the success shown in `out` holds even if a filter took lines out: every run of the tests that shows how
/// many there were also shows that none failed. A tool whose failures stand on a line of their own cannot tell.
pub(crate) fn is_whole(out: &str) -> bool {
    let count = |line: &Regex| line.find_iter(out).count();
    let node = count(&NODE_TESTS).max(count(&NODE_PASSED));
    let unittest = count(&UNITTEST_RAN);
    (node > 0 || unittest > 0 || PYTEST_PASSED.is_match(out)) && count(&NODE_NONE_FAILED) == node && count(&UNITTEST_OK) == unittest
}

pub(crate) fn parse(out: &str) -> Vec<Found> {
    let lines: Vec<&str> = out.lines().map(str::trim_end).collect();
    let mut errors = Errors::default();
    let has_pytest_summary = lines
        .iter()
        .any(|line| PYTEST_SUMMARY.captures(line).is_some_and(|c| c.get(3).is_some() || &c[1] == "ERROR"));
    let mut lint_file: Option<&str> = None;
    let mut at = 0;
    while at < lines.len() && errors.list.len() < MAX_ERRORS {
        let line = lines[at];
        let ahead = |count: usize| &lines[(at + 1).min(lines.len())..(at + 1 + count).min(lines.len())];

        if let Some(found) = RUSTC.captures(line) {
            if !RUSTC_SUMMARY.is_match(&found[2]) {
                let place = ahead(6)
                    .iter()
                    .take_while(|next| !RUSTC.is_match(next))
                    .find_map(|next| RUSTC_AT.captures(next));
                let code = found.get(1).map_or("", |code| code.as_str());
                // Without a code or a place it is a message from cargo; PLAIN_ERROR covers it.
                if !code.is_empty() || place.is_some() {
                    errors.add(
                        format!("{code} {}", &found[2]),
                        None,
                        place.as_ref().map(|p| &p[1]),
                        place.as_ref().map(|p| &p[2]),
                    );
                }
            }
        } else if let Some(found) = RUST_PANIC.captures(line) {
            let details: Vec<&str> = ahead(4)
                .iter()
                .map(|next| next.trim())
                .take_while(|next| !next.is_empty() && !next.starts_with("note:") && !next.starts_with("stack backtrace"))
                .collect();
            let first = details.first().copied().unwrap_or("panicked");
            errors.add(
                format!("{}: {}", &found[1], details.join(" ")),
                Some(format!("{}: {first}", &found[1])),
                Some(&found[2]),
                Some(&found[3]),
            );
        } else if let Some(found) = RUST_PANIC_OLD.captures(line) {
            errors.add(format!("{}: {}", &found[1], &found[2]), None, Some(&found[3]), Some(&found[4]));
        } else if let Some(found) = TSC.captures(line) {
            let row = found.get(2).or(found.get(3)).map(|row| row.as_str());
            errors.add(format!("{}: {}", &found[4], &found[5]), None, Some(&found[1]), row);
        } else if FILE_ONLY.is_match(line) {
            lint_file = Some(line);
        } else if let (Some(file), Some(found)) = (lint_file, ESLINT.captures(line)) {
            if &found[2] == "error" {
                let message = found[3].split_whitespace().collect::<Vec<_>>().join(" ");
                errors.add(message, None, Some(file), Some(&found[1]));
            }
        } else if let Some(found) = PYTEST_SUMMARY.captures(line) {
            let test = found.get(3).map_or("", |test| test.as_str());
            let detail = found.get(4).map_or("failed", |detail| detail.as_str());
            let name = found[2].rsplit('/').next().unwrap_or(&found[2]).to_owned();
            let row = lines
                .iter()
                .filter_map(|l| PYTEST_AT.captures(l))
                .find(|l| l[1] == found[2])
                .filter(|_| lines.iter().filter(|l| l.starts_with("FAILED ")).count() == 1)
                .map(|l| l[2].to_owned());
            let kind = detail.split([':', ' ']).next().unwrap_or(detail);
            errors.add(
                format!("{name}{test}: {detail}"),
                Some(format!("{name}{test}: {kind}")),
                Some(&found[2]),
                row.as_deref(),
            );
        } else if let (false, Some(found)) = (has_pytest_summary, PYTEST_E.captures(line)) {
            let place = ahead(40).iter().find_map(|next| PYTEST_AT.captures(next));
            errors.add(
                found[1].to_owned(),
                None,
                place.as_ref().map(|p| &p[1]),
                place.as_ref().map(|p| &p[2]),
            );
        } else if line == "Traceback (most recent call last):" {
            let end = ahead(200).iter().position(|next| PY_ERROR.is_match(next));
            if let Some(end) = end {
                let body = ahead(end);
                // The deepest frame outside installed packages is the one worth fixing.
                let frames: Vec<_> = body.iter().filter_map(|frame| PY_FRAME.captures(frame)).collect();
                let place = frames.iter().rfind(|frame| !is_external(&frame[1])).or(frames.last());
                // Code typed in the command itself failed, with no file of the project involved.
                let one_off = frames.first().is_some_and(|frame| matches!(&frame[1], "<string>" | "<stdin>"))
                    && frames.iter().all(|frame| &frame[1] == "<stdin>" || is_external(&frame[1]));
                if !one_off {
                    errors.add(
                        lines[at + 1 + end].to_owned(),
                        None,
                        place.map(|p| &p[1]),
                        place.map(|p| &p[2]),
                    );
                }
                at += end + 1;
            }
        } else if let Some(found) = VITEST.captures(line) {
            let block = ahead(60);
            let block = &block[..block.iter().position(|l| VITEST.is_match(l)).unwrap_or(block.len())];
            let detail = block.iter().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("failed");
            let place = block.iter().find_map(|l| VITEST_AT.captures(l));
            // Jest prints a similar heading, without a test name, before its own "●" blocks.
            if found.get(2).is_some() || JS_ERROR.is_match(detail) {
                let name = found.get(2).map_or("suite", |name| name.as_str());
                let kind = detail.split(':').next().unwrap_or(detail);
                errors.add(
                    format!("{name}: {detail}"),
                    Some(format!("{name}: {kind}")),
                    place.as_ref().map(|p| &p[1]).or(Some(&found[1])),
                    place.as_ref().map(|p| &p[2]),
                );
            }
            at += block.iter().position(|l| JS_ERROR.is_match(l.trim())).map_or(0, |skip| skip + 1);
        } else if let Some(found) = JEST.captures(line) {
            if !found[1].starts_with("Console") && !found[1].contains("Validation") {
                let block = ahead(60);
                let block = &block[..block.iter().position(|l| JEST.is_match(l)).unwrap_or(block.len())];
                let details: Vec<&str> = block
                    .iter()
                    .map(|l| l.trim())
                    .take_while(|l| !l.starts_with("at ") && !l.contains(" | "))
                    .filter(|l| !l.is_empty())
                    .take(4)
                    .collect();
                let place = block
                    .iter()
                    .filter_map(|l| JS_FRAME.captures(l))
                    .find(|frame| !is_external(&frame[1]));
                let first = details.first().copied().unwrap_or("failed");
                errors.add(
                    format!("{}: {}", &found[1], details.join(" ")),
                    Some(format!("{}: {first}", &found[1])),
                    place.as_ref().map(|p| &p[1]),
                    place.as_ref().map(|p| &p[2]),
                );
                at += block.iter().position(|l| JS_ERROR.is_match(l.trim())).map_or(0, |skip| skip + 1);
            }
        } else if let (Some(found), Some("---")) = (NODE_TAP.captures(line), ahead(1).first().map(|next| next.trim())) {
            let block = ahead(200);
            let block = &block[..block.iter().position(|next| next.trim() == "...").unwrap_or(block.len())];
            if let Some((detail, file, row)) = node_tap(block).filter(|_| !found[1].contains(" # TODO")) {
                errors.add_node(&found[1], detail, file, row, &lines[..at]);
            }
            at += block.len();
        } else if let (Some(found), Some(name)) =
            (NODE_SPEC.captures(line), ahead(1).first().and_then(|next| next.strip_prefix("✖ ")))
        {
            let block = &ahead(200)[1..];
            let block = &block[..block.iter().position(|next| NODE_SPEC.is_match(next)).unwrap_or(block.len())];
            let place = block.iter().filter_map(|next| NODE_FRAME.captures(next)).find(|frame| !is_external(&frame[1]));
            let place = place.as_ref().unwrap_or(&found);
            let detail = block
                .iter()
                .map(|next| next.trim())
                .take_while(|next| !next.starts_with("at "))
                .filter(|next| !next.is_empty())
                .take(NODE_DETAILS)
                .collect::<Vec<_>>();
            errors.add_node(&NODE_TIME.replace(name, ""), detail, &place[1], &place[2], &lines[..at]);
            at += 1 + block.len();
        } else if let Some(found) = GO_FAIL.captures(line) {
            let place = ahead(40)
                .iter()
                .take_while(|next| !GO_FAIL.is_match(next))
                .find_map(|next| GO_AT.captures(next));
            // A failing parent test only repeats what its subtests report.
            let parent = ahead(400).iter().any(|next| {
                GO_FAIL.captures(next).is_some_and(|sub| sub[1].starts_with(&format!("{}/", &found[1])))
            });
            if !parent {
                let detail = place.as_ref().map_or("failed", |p| p.get(3).map_or("", |d| d.as_str()));
                errors.add(
                    format!("{}: {detail}", &found[1]),
                    None,
                    place.as_ref().map(|p| &p[1]),
                    place.as_ref().map(|p| &p[2]),
                );
            }
        } else if let Some(found) = GO_BUILD.captures(line) {
            errors.add(found[3].to_owned(), None, Some(&found[1]), Some(&found[2]));
        } else if let Some(found) = GENERIC.captures(line) {
            let message = found.get(3).or(found.get(4)).map_or("", |m| m.as_str());
            errors.add(message.to_owned(), None, Some(&found[1]), Some(&found[2]));
        } else if let Some(found) = RUFF_CODE.captures(line) {
            if let Some(place) = ahead(2).iter().find_map(|next| RUSTC_AT.captures(next)) {
                errors.add(format!("{} {}", &found[1], &found[2]), None, Some(&place[1]), Some(&place[2]));
            }
        } else if let Some(found) = JS_ERROR.captures(line) {
            let place = ahead(12)
                .iter()
                .take_while(|next| next.trim_start().starts_with("at "))
                .filter_map(|next| JS_FRAME.captures(next))
                .find(|frame| !is_external(&frame[1]));
            if let Some(place) = place {
                errors.add(found[1].to_owned(), None, Some(&place[1]), Some(&place[2]));
            }
        }
        at += 1;
    }
    let lacks_tool = lines.iter().any(|line| MISSING_TOOL.is_match(line));
    if errors.list.is_empty()
        && let Some(line) = lines.iter().find(|line| {
            PLAIN_ERROR.is_match(line)
                && !MISSING_TOOL.is_match(line)
                && !(lacks_tool && RUNNER_ERROR.is_match(line))
                && !RUSTC.captures(line).is_some_and(|found| RUSTC_SUMMARY.is_match(&found[2]))
        })
    {
        errors.add((*line).to_owned(), None, None, None);
    }
    errors.list
}

/// Lines of a message of Node's test runner that are kept: a comparison takes a few.
const NODE_DETAILS: usize = 8;

/// What went wrong and where, from the block under a `not ok`. Nothing for a suite, which only repeats its tests.
fn node_tap<'a>(block: &[&'a str]) -> Option<(Vec<&'a str>, &'a str, &'a str)> {
    let field = |name: &str| {
        block.iter().enumerate().find_map(|(at, line)| {
            let found = NODE_FIELD.captures(line).filter(|found| &found[2] == name)?;
            Some((at, found.get(1)?.len(), found.get(3)?.as_str()))
        })
    };
    let bare = |text: &'a str| text.trim_matches(['\'', '"']);
    if field("failureType").is_some_and(|(_, _, kind)| bare(kind) == "subtestsFailed") {
        return None;
    }
    let place = NODE_PLACE.captures(bare(field("location")?.2))?;
    let frame = block.iter().filter_map(|line| NODE_FRAME.captures(line)).find(|frame| !is_external(&frame[1]));
    let place = frame.unwrap_or(place);
    let (at, indent, error) = field("error")?;
    let detail = if error.starts_with(['|', '>']) {
        let is_inside = |line: &&&str| line.trim().is_empty() || line.len() - line.trim_start().len() > indent;
        let text = block[at + 1..].iter().take_while(is_inside).map(|line| line.trim());
        text.filter(|line| !line.is_empty()).take(NODE_DETAILS).collect()
    } else {
        vec![bare(error)]
    };
    Some((detail, place.get(1)?.as_str(), place.get(2)?.as_str()))
}

fn is_external(path: &str) -> bool {
    ["node_modules/", "node:", "site-packages/", "/lib/python", "<frozen", "<string>", "internal/"]
        .iter()
        .any(|part| path.contains(part))
}

#[derive(Default)]
struct Errors {
    list: Vec<Found>,
    seen: HashSet<(Option<String>, String)>,
}

impl Errors {
    /// Both formats of Node's test runner give the same error the same identity.
    fn add_node<'a>(&mut self, name: &str, mut detail: Vec<&'a str>, file: &str, row: &str, before: &[&'a str]) {
        // A file that cannot be read has no test to blame: its error was printed before.
        if matches!(detail.as_slice(), ["test failed" | "'test failed'"])
            && let Some(line) = before.iter().rev().take(60).find(|line| NODE_THROWN.is_match(line))
        {
            detail = vec![line.trim_start_matches("# ")];
        }
        let first = detail.first().copied().unwrap_or("failed");
        let first = NODE_THROWN.captures(first).map_or(first, |found| found.get(2).map_or(first, |text| text.as_str()));
        let key = format!("{name}: {first}");
        self.add(format!("{name}: {}", detail.join(" ")), Some(key), Some(file), Some(row));
    }

    fn add(&mut self, message: String, key: Option<String>, path: Option<&str>, line: Option<&str>) {
        let message = crate::shorten(message.trim(), MAX_MESSAGE);
        if message.is_empty() {
            return;
        }
        let path = path.map(|path| path.trim_start_matches("./").to_owned());
        let identity = (path.clone(), normalise(key.as_deref().unwrap_or(&message)));
        if self.seen.insert(identity) {
            self.list.push(Found { message, key, path, line: line.and_then(|line| line.parse().ok()) });
        }
    }
}

/// Removes what changes between two sightings of the same error.
fn normalise(message: &str) -> String {
    let text = ADDRESS.replace_all(message, "#");
    let text = ANY_PATH.replace_all(&text, "$1");
    let text = NUMBER.replace_all(&text, "#");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn fingerprint(found: &Found, path: Option<&str>) -> String {
    let message = normalise(found.key.as_deref().unwrap_or(&found.message));
    let text = format!("{}\n{message}", path.unwrap_or(""));
    blake3::hash(text.as_bytes()).to_hex()[..32].to_owned()
}
