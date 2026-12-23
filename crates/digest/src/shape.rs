//! Shorter ways to write the same output: every rewrite here keeps all the facts of the original.

use regex::Regex;
use std::{collections::HashSet, sync::LazyLock};

/// Lines that must survive any shortening: problems and places in files.
static ALARM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)error|fail|\bwarn|panic|exception|traceback|fatal|abort|denied|not found|no such|cannot|can't",
        r"|timed? ?out|killed|segfault|segmentation|could not|unable to|refused|out of memory|no space|corrupt|conflict|unhandled|rejected|✗|✖|✕|×|\S\.\w{1,6}[:(]\d+",
    ))
    .unwrap()
});

/// `path:12:text`, as printed by grep, linters and compilers, or `path-12-text` around a match.
static PLACE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^((?:[^\s:]*/)?[^\s:/]*\.\w{1,8}|[^\s:]*/[^\s:]+?)(:\d+[:-].*|-\d+-.*)$").unwrap());

/// `path:12:text` alone. The path may have numbers between dashes itself.
static MATCH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([^\s:]*/[^\s:]+|[^\s:/]*\.\w{1,8})(:\d+[:-].*)$").unwrap());
static BESIDE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^-\d+-").unwrap());

/// One entry of `ls -l`: mode, links, owner, group, the rest.
static ENTRY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([-dlbcps][-rwxsStT]{9}[@+.]?)\s+\d+\s+(\S+)\s+(\S+)\s+(\d+\s.+)$").unwrap()
});

/// A path alone on its line.
static PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\.{0,2}/?(?:[\w.@+-]+/)+[\w.@+-]*$").unwrap());

const LONG_LINE: usize = 1_000;
const LINE_HEAD: usize = 500;
const LINE_TAIL: usize = 100;
/// Characters kept on each side of what the command searched for.
const AROUND: usize = 120;

pub(crate) fn is_alarm(line: &str) -> bool {
    ALARM.is_match(line)
}

/// Writes a path shared by several consecutive `path:line:` results once, as ripgrep does.
pub(crate) fn group_places(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut parts: Vec<Option<(&str, &str)>> = lines
        .iter()
        .map(|line| {
            let found = MATCH.captures(line)?;
            Some((found.get(1)?.as_str(), found.get(2)?.as_str()))
        })
        .collect();
    // `path-12-text` is only clear when the same path also has a match.
    let known: HashSet<&str> = parts.iter().flatten().map(|(path, _)| *path).collect();
    for (part, line) in parts.iter_mut().zip(&lines).filter(|(part, _)| part.is_none()) {
        *part = line
            .match_indices('-')
            .take(20)
            .map(|(at, _)| line.split_at(at))
            .find(|(path, rest)| known.contains(path) && BESIDE.is_match(rest));
    }
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut at = 0;
    while at < lines.len() {
        let Some((path, _)) = parts[at] else {
            out.push(lines[at].to_owned());
            at += 1;
            continue;
        };
        let end = (at..lines.len())
            .find(|&next| parts[next].is_none_or(|(other, _)| other != path))
            .unwrap_or(lines.len());
        if (end - at - 1) * path.len() > end - at + 24 {
            out.push(format!("[{} lines in {path}]", end - at));
            out.extend(parts[at..end].iter().flatten().map(|(_, rest)| rest[1..].to_owned()));
        } else {
            out.extend(lines[at..end].iter().map(|line| (*line).to_owned()));
        }
        at = end;
    }
    out.join("\n")
}

/// Says the owner once when all entries of `ls -l` share it, and drops link counts and padding.
pub(crate) fn compact_listing(text: &str) -> String {
    let mut owner: Option<(String, String)> = None;
    let mut entries = 0;
    for line in text.split('\n') {
        let Some(found) = ENTRY.captures(line) else { continue };
        let this = (found[2].to_owned(), found[3].to_owned());
        if owner.get_or_insert_with(|| this.clone()) != &this {
            return text.to_owned();
        }
        entries += 1;
    }
    let Some((user, group)) = owner.filter(|_| entries >= 4) else { return text.to_owned() };
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| match ENTRY.captures(line) {
            Some(found) => format!("{} {}", &found[1], &found[4]),
            None => line.to_owned(),
        })
        .collect();
    format!("[all owned by {user} {group}]\n{}", lines.join("\n"))
}

/// Writes the folder shared by a run of bare paths once.
pub(crate) fn group_paths(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut at = 0;
    while at < lines.len() {
        let end = (at..lines.len()).find(|&next| !PATH.is_match(lines[next])).unwrap_or(lines.len());
        if end == at {
            out.push(lines[at].to_owned());
            at += 1;
            continue;
        }
        let run = &lines[at..end];
        let shared = shared_folder(run);
        if run.len() >= 4 && shared.len() >= 8 {
            out.push(format!("[{} paths under {shared}]", run.len()));
            out.extend(run.iter().map(|path| {
                let rest = &path[shared.len()..];
                if rest.is_empty() { ".".to_owned() } else { rest.to_owned() }
            }));
        } else {
            out.extend(run.iter().map(|path| (*path).to_owned()));
        }
        at = end;
    }
    out.join("\n")
}

fn shared_folder<'a>(paths: &[&'a str]) -> &'a str {
    let first = paths[0];
    let mut len = first.len();
    for path in paths {
        len = first.bytes().zip(path.bytes()).take(len).take_while(|(a, b)| a == b).count();
    }
    // Paths are ASCII here, so any byte is a boundary.
    first[..len].rfind('/').map_or("", |slash| &first[..=slash])
}

/// Cuts the middle of very long search results, keeping what was searched for.
pub(crate) fn clip_long_lines(text: &str, wanted: &[String]) -> String {
    let lines: Vec<String> = text.split('\n').map(|line| clip(line, wanted)).collect();
    lines.join("\n")
}

fn clip(line: &str, wanted: &[String]) -> String {
    // Its own place at the start is always kept.
    let found = PLACE.captures(line).and_then(|found| found.get(2)).map_or(line, |rest| rest.as_str());
    if line.len() <= LONG_LINE || is_alarm(found) {
        return line.to_owned();
    }
    let mut keep = vec![(0, LINE_HEAD), (line.len() - LINE_TAIL, line.len())];
    let lower = line.to_ascii_lowercase();
    for word in wanted {
        for (at, _) in lower.match_indices(word.as_str()) {
            keep.push((at.saturating_sub(AROUND), (at + word.len() + AROUND).min(line.len())));
        }
    }
    keep.sort_unstable();
    let mut out = String::new();
    let mut done = 0;
    for (from, to) in keep {
        let (from, to) = (floor(line, from.max(done)), floor(line, to));
        if to <= done {
            continue;
        }
        if from > done {
            out.push_str(&format!("[...{} chars...]", from - done));
        }
        out.push_str(&line[from..to]);
        done = to;
    }
    if out.len() < line.len() { out } else { line.to_owned() }
}

fn floor(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Folds lines repeated one after another, however short the output is.
pub(crate) fn fold_repeats(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut at = 0;
    while at < lines.len() {
        let same = lines[at..].iter().take_while(|line| **line == lines[at]).count();
        out.push(lines[at].to_owned());
        let note = format!("[same line {} more times]", same - 1);
        if same > 2 && (same - 1) * (lines[at].len() + 1) > note.len() {
            out.push(note);
        } else {
            out.extend(std::iter::repeat_n(lines[at].to_owned(), same - 1));
        }
        at += same;
    }
    out.join("\n")
}
