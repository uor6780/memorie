//! Replaces text that the agent already has in its context by a reference to it.

use crate::{Earlier, shape};
use std::collections::HashMap;

/// Shorter outputs are cheaper to read than to look up.
const WHOLE: usize = 400;
const BLOCK_LINES: usize = 8;
const BLOCK: usize = 800;
const COMMAND: usize = 80;

/// The whole output was already shown, in one piece, by one earlier command.
pub(crate) fn whole(out: &str, earlier: &[Earlier]) -> Option<String> {
    let text = out.trim_matches('\n');
    if text.len() < WHOLE {
        return None;
    }
    let same = earlier.iter().rev().find(|before| contains_lines(before.shown, text))?;
    let lines = text.lines().count();
    let how = if same.shown.trim_matches('\n') == text { "unchanged since" } else { "all of it is inside" };
    let mut result = format!(
        "[Memorie: {lines} lines, {how} the output of {} above (id {}).]",
        name(same.command),
        same.id
    );
    for line in text.lines().filter(|line| shape::is_alarm(line)) {
        result.push('\n');
        result.push_str(line);
    }
    Some(result)
}

/// Long runs of lines already shown are replaced; new or changed lines and all alarms stay.
pub(crate) fn blocks(out: &str, earlier: &[Earlier]) -> String {
    let old: Vec<Vec<&str>> = earlier.iter().map(|before| before.shown.split('\n').collect()).collect();
    let mut places: HashMap<&str, Vec<(usize, usize)>> = HashMap::new();
    for (which, lines) in old.iter().enumerate() {
        for (at, line) in lines.iter().enumerate().filter(|(_, line)| line.len() > 8) {
            let known = places.entry(line).or_default();
            // Very common lines are poor anchors and slow to try.
            if known.len() < 16 {
                known.push((which, at));
            }
        }
    }
    let lines: Vec<&str> = out.split('\n').collect();
    let mut result: Vec<String> = Vec::with_capacity(lines.len());
    let mut at = 0;
    while at < lines.len() {
        let best = places.get(lines[at]).into_iter().flatten().map(|&(which, from)| {
            let run = lines[at..].iter().zip(&old[which][from..]).take_while(|(new, old)| new == old).count();
            (run, which)
        });
        if let Some((run, which)) = best.max() {
            let block = &lines[at..at + run];
            let size: usize = block.iter().map(|line| line.len() + 1).sum();
            if run >= BLOCK_LINES && size >= BLOCK {
                let before = &earlier[which];
                let mark = format!(
                    "[{run} lines same as in the output of {} above (id {})]",
                    name(before.command),
                    before.id
                );
                let alarms: Vec<&str> = block.iter().copied().filter(|line| shape::is_alarm(line)).collect();
                let kept: usize = alarms.iter().map(|line| line.len() + 1).sum();
                if mark.len() + kept < size / 2 {
                    result.push(mark);
                    result.extend(alarms.into_iter().map(str::to_owned));
                } else {
                    // Trying again from each of its lines would take quadratic time.
                    result.extend(block.iter().map(|line| (*line).to_owned()));
                }
                at += run;
                continue;
            }
        }
        result.push(lines[at].to_owned());
        at += 1;
    }
    result.join("\n")
}

/// `part` appears in `text` as complete lines.
fn contains_lines(text: &str, part: &str) -> bool {
    text.match_indices(part).any(|(at, _)| {
        let end = at + part.len();
        (at == 0 || text.as_bytes()[at - 1] == b'\n')
            && (end == text.len() || text.as_bytes()[end] == b'\n')
    })
}

fn name(command: &str) -> String {
    let clean = crate::redact(command);
    let line = clean.split_whitespace().collect::<Vec<_>>().join(" ").replace('`', "'");
    format!("`{}`", crate::shorten(&line, COMMAND))
}
