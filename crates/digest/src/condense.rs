use crate::command::Command;
use regex::Regex;
use std::{borrow::Cow, sync::LazyLock};

/// Below this size, shortening costs more attention than it saves.
const WORTH_IT: usize = 4_000;
const CONTEXT_BEFORE: usize = 1;
const CONTEXT_AFTER: usize = 3;
const TAIL: usize = 25;
const HEAD: usize = 3;

static ANSI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[()][0-9A-Za-z]|[=>78cDEHMNOZ])").unwrap()
});

/// Lines that only say that something went well or is under way.
static ROUTINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"^\s*(?:$",
        r"|(?:Compiling|Checking|Downloading|Downloaded|Fresh|Building|Updating|Locking|Adding|Documenting|Installing|Installed|Unpacking|Blocking) \S",
        r"|test .+ \.\.\. (?:ok|ignored(?:, .*)?)$",
        r"|(?:✓|✔|√) ",
        r"|PASS\s+\S",
        r"|=== (?:RUN|PAUSE|CONT)\s",
        r"|--- (?:PASS|SKIP): ",
        r"|ok\s+\S+\s+(?:\(cached\)|[\d.]+s)\s*$",
        r"|\?\s+\S+\s+\[no test files\]",
        r"|\S+(?:::\S+)+(?: .*)? (?:PASSED|SKIPPED)(?:\s+\[\s*\d+%\])?$",
        r"|\S+\.py [.s]+(?:\s+\[\s*\d+%\])?$",
        r"|(?:npm )?(?:http|timing|sill|verb) ",
        r"|(?:Collecting|Requirement already satisfied:|Using cached|Preparing metadata) ?",
        r"|Test Case '.+' (?:started\.|passed \(.*)$",
        r"|\[\d+/\d+\] (?:Compiling|Building|Linking|Emitting) ",
        r")",
    ))
    .unwrap()
});

/// Trouble told in a line that otherwise reports progress.
static TROUBLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)\b(?:error|failed|failure|warning|fatal|corrupt(?:ed)?)\b|denied|not found|could not|cannot|can't|unable to",
        r"|timed? ?out\b|refused|no space|out of memory",
    ))
    .unwrap()
});
/// Lines that report a step, not a passing test, whose name may well say "error".
static STEP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(?:[A-Z][a-z]+ |\[\d|(?:npm )?(?:http|timing|sill|verb) )").unwrap());

static IMPORTANT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)error|fail|panic|assert|exception|traceback|fatal|abort|expected|received|actual|undefined|unresolved",
        r"|cannot|can't|denied|not found|missing|invalid|unexpected|timed? ?out|killed|segfault|segmentation|could not|unable to|refused|out of memory|no space|corrupt|conflict|unhandled|rejected|signal|exit(?:ed)? ",
        r"|\bwarn|generated \d+ warn|test result|\b\d+ (?:passed|skipped|problems?|tests?)\b|^\s*(?:left|right|note|help|caused by)\b",
        r"|✗|✖|✕|×|●|❯|FAIL|^E |^>|^\s*\d* \||-->|\S\.\w{1,6}[:(]\d+",
    ))
    .unwrap()
});

/// Removes terminal colours and the overwritten steps of progress bars.
pub(crate) fn plain(text: &str) -> Cow<'_, str> {
    if !text.contains(['\x1b', '\r']) {
        return Cow::Borrowed(text);
    }
    let text = ANSI.replace_all(text, "");
    if !text.contains('\r') {
        return Cow::Owned(text.into_owned());
    }
    let mut clean = String::with_capacity(text.len());
    for (at, line) in text.split('\n').enumerate() {
        if at > 0 {
            clean.push('\n');
        }
        let line = line.trim_end_matches('\r');
        let (steps, last) = line.rsplit_once('\r').unwrap_or(("", line));
        // A problem stays even when the next step was written over it; the same one only once.
        let mut told = Vec::new();
        for step in steps.split('\r').filter(|step| TROUBLE.is_match(step)) {
            let words: String = step.chars().filter(|letter| letter.is_alphabetic()).collect();
            if !told.contains(&words) {
                clean.push_str(step);
                clean.push('\n');
                told.push(words);
            }
        }
        clean.push_str(last);
    }
    Cow::Owned(clean)
}

pub(crate) fn condense(cmd: &str, out: &str, max_chars: usize) -> Option<String> {
    condense_from(cmd, out, max_chars, WORTH_IT.max(max_chars))
}

/// The same, for outputs longer than `from`.
pub(crate) fn condense_from(cmd: &str, out: &str, max_chars: usize, from: usize) -> Option<String> {
    if out.len() <= from || !Command::parse(cmd).noisy {
        return None;
    }
    let text = plain(out);
    let lines: Vec<&str> = text.trim_end().split('\n').map(str::trim_end).collect();
    let mut keep: Vec<bool> = lines.iter().map(|line| !ROUTINE.is_match(line) || STEP.is_match(line) && TROUBLE.is_match(line)).collect();
    for at in 1..lines.len() {
        if lines[at] == lines[at - 1] {
            keep[at] = false;
        }
    }
    let mut result = render(&lines, &keep, "passing, progress, repeated or routine lines");
    if result.len() > max_chars {
        narrow(&lines, &mut keep);
        result = render(&lines, &keep, "passing or routine lines, and other text with no sign of a problem");
    }
    // Going over `max_chars` is better than losing a failure, unless little is saved.
    (result.len() * 10 <= out.len() * 6).then_some(result)
}

/// Keeps only what matters, its surroundings, and both ends.
fn narrow(lines: &[&str], keep: &mut [bool]) {
    let mut near = vec![false; lines.len()];
    for (at, line) in lines.iter().enumerate() {
        if keep[at] && IMPORTANT.is_match(line) {
            let from = at.saturating_sub(CONTEXT_BEFORE);
            let to = (at + CONTEXT_AFTER + 1).min(lines.len());
            near[from..to].fill(true);
        }
    }
    for (at, kept) in keep.iter_mut().enumerate() {
        *kept &= near[at] || at < HEAD || at + TAIL >= lines.len();
    }
}

fn render(lines: &[&str], keep: &[bool], what: &str) -> String {
    let omitted = keep
        .iter()
        .zip(lines)
        .filter(|(kept, line)| !**kept && !line.is_empty())
        .count();
    let mut out = format!(
        "[Memorie: {omitted} of {} lines omitted ({what}). Failures and the end are kept.]\n",
        lines.len()
    );
    let mut at = 0;
    while at < lines.len() {
        if keep[at] {
            out.push_str(lines[at]);
            out.push('\n');
            at += 1;
            continue;
        }
        let end = (at..lines.len()).find(|&next| keep[next]).unwrap_or(lines.len());
        let hidden = lines[at..end].iter().filter(|line| !line.is_empty()).count();
        if at > 0 && hidden > 0 && lines[at..end].iter().all(|line| *line == lines[at - 1]) {
            out.push_str(&format!("[same line {hidden} more times]\n"));
        } else if hidden > 0 {
            out.push_str(&format!("[{hidden} lines omitted]\n"));
        }
        at = end;
    }
    out.truncate(out.trim_end().len());
    out
}
