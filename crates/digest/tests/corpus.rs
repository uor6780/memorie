//! Runs over real outputs kept outside the repository:
//! `MEMORIE_CORPUS=corpus.jsonl cargo test -p digest --release --test corpus -- --ignored --nocapture`
//! Each line: {"s": context, "tool", "cmd", "out"}; tool "COMPACT" marks a compaction. Prints numbers only.

use digest::{Earlier, condense, shorten_output, shorten_web};
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

const KEPT: usize = 40;

#[derive(Default)]
struct Sum {
    count: usize,
    changed: usize,
    before: usize,
    old: usize,
    after: usize,
}

fn family(cmd: &str) -> String {
    let skip = ["cd", "echo", "export", "set", "sleep", "source", "#", "date", "mkdir"];
    cmd.split(['|', '&', ';', '\n'])
        .filter_map(|part| part.split_whitespace().find(|word| !word.contains('=')))
        .map(|word| word.rsplit('/').next().unwrap_or(word).to_owned())
        .find(|word| !skip.contains(&word.as_str()))
        .unwrap_or_else(|| "other".into())
}

/// Undoes the grouping of `path:line:` results.
fn expand(text: &str) -> HashSet<String> {
    let header = Regex::new(r"^\[(\d+) lines in (.+)\]$").unwrap();
    let folder = Regex::new(r"^\[(\d+) paths under (.+)\]$").unwrap();
    let (mut prefix, mut left, mut place) = (String::new(), 0, false);
    let mut lines = HashSet::new();
    for line in text.lines() {
        if left > 0 {
            left -= 1;
            // `12:text` is a match and `12-text` a line around it.
            let mark = if !place {
                ""
            } else if line.trim_start_matches(|c: char| c.is_ascii_digit()).starts_with('-') {
                "-"
            } else {
                ":"
            };
            lines.insert(format!("{prefix}{mark}{line}").trim_end().to_owned());
        } else if let Some(found) = header.captures(line) {
            (prefix, left, place) = (found[2].to_owned(), found[1].parse().unwrap(), true);
        } else if let Some(found) = folder.captures(line) {
            (prefix, left, place) = (found[2].to_owned(), found[1].parse().unwrap(), false);
        } else {
            lines.insert(line.trim_end().to_owned());
        }
    }
    lines
}

/// A very long search result may lose its middle, but not its place nor a word about a problem.
fn clipped(line: &str, have: &HashSet<String>, alarm: &Regex) -> bool {
    let Some(start) = line.get(..line.floor_char_boundary(400)) else { return false };
    line.len() > 1_000
        && have.iter().any(|kept| {
            kept.starts_with(start)
                && kept.contains(" chars...]")
                && alarm.find_iter(line).all(|word| kept.contains(word.as_str()))
        })
}

#[test]
#[ignore = "needs a local corpus in MEMORIE_CORPUS"]
fn nothing_important_is_lost_in_real_outputs() {
    let corpus = std::fs::read_to_string(std::env::var("MEMORIE_CORPUS").unwrap()).unwrap();
    let alarm = Regex::new(
        r"(?i)\b(?:error|errors|failed|failure|failures|failing|warning|warnings|panic|panicked|fatal)\b|\S\.\w{1,6}[:(]\d+",
    )
    .unwrap();
    // A passing test or a compiled crate may have such a word in its name.
    let routine = Regex::new(
        r"^\s*(?:(?:Compiling|Checking|Downloading|Downloaded|Fresh|Adding|Building|Updating) \S|test .+ \.\.\. (?:ok|ignored)|[✓✔√] |PASS |--- PASS|=== |\S+(?:::\S+)+.* (?:PASSED|SKIPPED))|\brwx|^[-dl][-rwx]{9}",
    )
    .unwrap();
    let ansi = Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]").unwrap();
    let mut sums: BTreeMap<String, Sum> = BTreeMap::new();
    let mut seen: HashMap<String, VecDeque<(i64, String, String)>> = HashMap::new();
    let (mut checked, mut lost, mut longer) = (0, 0, 0);
    let mut lost_by: BTreeMap<String, usize> = BTreeMap::new();
    let mut slowest = std::time::Duration::ZERO;
    for (id, line) in corpus.lines().enumerate() {
        let item: Value = serde_json::from_str(line).unwrap();
        let [context, tool, cmd, out] = ["s", "tool", "cmd", "out"].map(|key| item[key].as_str().unwrap());
        let history = seen.entry(context.to_owned()).or_default();
        if tool == "COMPACT" {
            history.clear();
            continue;
        }
        let earlier: Vec<Earlier> = history
            .iter()
            .map(|(id, command, shown)| Earlier { id: *id, command, shown })
            .collect();
        let start = std::time::Instant::now();
        // Claude ignores a replacement for a failed command.
        let short = if item["err"] == true {
            None
        } else if tool == "Bash" {
            shorten_output(cmd, out, 3_000, id as i64, &earlier, false)
        } else {
            shorten_web(out, id as i64, &earlier, false)
        };
        slowest = slowest.max(start.elapsed());
        let scope = if context.contains("/subagents/") { "subagent" } else { "main" };
        let old = if tool == "Bash" && item["err"] != true { condense(cmd, out, 3_000) } else { None };
        let family = if tool == "Bash" { family(cmd) } else { tool.to_owned() };
        for name in [format!("= {tool} {scope}"), family.clone()] {
            let sum = sums.entry(name).or_default();
            sum.count += 1;
            sum.before += out.len();
            sum.old += old.as_ref().map_or(out.len(), String::len);
            sum.after += short.as_ref().map_or(out.len(), String::len);
            sum.changed += usize::from(short.is_some());
        }
        if let Some(short) = &short {
            longer += usize::from(short.len() >= out.len());
            let have = expand(short);
            let clean = ansi.replace_all(out, "");
            for line in clean.lines().map(|line| line.rsplit('\r').next().unwrap().trim_end()) {
                if alarm.is_match(line) && !routine.is_match(line) {
                    checked += 1;
                    if !have.contains(line) && !clipped(line, &have, &alarm) {
                        lost += 1;
                        *lost_by.entry(family.clone()).or_default() += 1;
                        if std::env::var("MEMORIE_CORPUS_SHOW").is_ok() && lost < 40 {
                            println!("LOST {id} {}", line.chars().take(200).collect::<String>());
                        }
                    }
                }
            }
        }
        history.push_back((id as i64, cmd.to_owned(), short.unwrap_or_else(|| out.to_owned())));
        if history.len() > KEPT {
            history.pop_front();
        }
    }
    let mut rows: Vec<_> = sums.into_iter().collect();
    rows.sort_by_key(|(name, sum)| (!name.starts_with('='), std::cmp::Reverse(sum.before - sum.after)));
    println!("tokens estimated as bytes / 4; slowest call {slowest:?}");
    println!("{:<22}{:>7}{:>9}{:>12}{:>12}{:>12}{:>8}", "family", "calls", "changed", "original", "condense", "now", "saved");
    for (name, sum) in rows.iter().take(26) {
        let saved = 100.0 * (sum.before - sum.after) as f64 / sum.before.max(1) as f64;
        println!(
            "{name:<22}{:>7}{:>9}{:>12}{:>12}{:>12}{saved:>7.1}%",
            sum.count, sum.changed, sum.before / 4, sum.old / 4, sum.after / 4
        );
    }
    println!("important lines checked {checked}, lost {lost} {lost_by:?}, longer results {longer}");
    assert_eq!((lost, longer), (0, 0));
}
