//! Workflow scripts start each agent with every tool and connector, and no setting changes that.
//! For `launch`, this makes the agents of a script that names no type start as the short `general-purpose`. One that
//! turns out to need another tool, and has changed nothing yet, is started again exactly as the script says.
//!
//! A script is changed only when every part of it is understood. Anything unusual stays as it is.

use crate::install::has_short;
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

/// Added at the end: a function declared there works in the whole script, and `meta` stays first.
const LIGHT: &str = include_str!("workflow.js");
const NAME: &str = "__light";
/// The tool takes scripts of up to 512 KB.
const LONGEST: usize = 400_000;
/// How far back a refusal is looked for.
const TAIL: u64 = 1_000_000;
/// Claude Code's reasons when automatic mode does not accept a call that a hook changed.
const REFUSED: [&str; 2] = [
    "a hook changed this call's input after auto mode reviewed it",
    "another call in this response was changed after auto mode reviewed it",
];

/// Takes the whole input of a PreToolUse hook and gives the new `tool_input`, or nothing to leave the call as
/// it is. The caller must not add a permission decision: that would skip the person's approval.
pub(crate) fn light(input: &Value) -> Option<Value> {
    let call = &input["tool_input"];
    // A saved script or a run that goes on already has the change, if its first launch got it.
    if input["tool_name"] != "Workflow" || ["scriptPath", "resumeFromRunId", "name"].iter().any(|key| !call[key].is_null()) {
        return None;
    }
    let script = rewrite(call["script"].as_str()?)?;
    if !has_short(input["cwd"].as_str().map(Path::new)).unwrap_or(false) || was_refused(input["transcript_path"].as_str()) {
        return None;
    }
    let mut call = call.clone();
    call["script"] = script.into();
    Some(call)
}

/// After a refusal Claude Code asks for the same call again, and a change would be refused again.
fn was_refused(transcript: Option<&str>) -> bool {
    let read = |path: &str| -> std::io::Result<Vec<u8>> {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        file.seek(SeekFrom::Start(size.saturating_sub(TAIL)))?;
        let mut text = Vec::new();
        file.read_to_end(&mut text)?;
        Ok(text)
    };
    let Some(Ok(text)) = transcript.map(read) else { return false };
    String::from_utf8_lossy(&text)
        .lines()
        .any(|line| line.contains("\"is_error\":true") && REFUSED.iter().any(|reason| line.contains(reason)))
}

/// The script with every `agent()` call going through `LIGHT`.
fn rewrite(script: &str) -> Option<String> {
    if script.len() > LONGEST || script.contains(NAME) {
        return None;
    }
    let (code, pairs) = code(script.as_bytes())?;
    let words = words(&code);
    let text = |&(start, end): &(usize, usize)| &code[start..end];
    let first: Vec<_> = words.iter().take(3).map(text).collect();
    if first != [&b"export"[..], b"const", b"meta"] || !code.trim_ascii_start().starts_with(b"export") {
        return None;
    }
    // The added function uses it.
    if words.iter().any(|word| text(word) == b"JSON" && !code[word.1..].starts_with(b".")) {
        return None;
    }
    if words.iter().skip(1).map(text).any(|word| {
        matches!(word, b"export" | b"import" | b"eval" | b"Function" | b"globalThis" | b"with")
    }) {
        return None;
    }

    let mut calls = Vec::new();
    for (at, word) in words.iter().enumerate().filter(|(_, word)| text(word) == b"agent") {
        let before = code[..word.0].trim_ascii_end();
        let next = word.1 + code[word.1..].iter().position(|c| !c.is_ascii_whitespace())?;
        let is_spread = before.ends_with(b"...");
        // `item.agent` and `{ agent: ... }` are other things with the same name.
        if (before.ends_with(b".") && !is_spread) || (code[next] == b':' && matches!(before.last(), Some(b'{' | b','))) {
            continue;
        }
        // Passed on, given a new meaning or declared again.
        if code[next] != b'(' || is_spread {
            return None;
        }
        let is_joined = at > 0 && words[at - 1].1 == before.len();
        if is_joined && matches!(text(&words[at - 1]), b"function" | b"async" | b"get" | b"set" | b"static" | b"new" | b"class") {
            return None;
        }
        let after = code[pairs.get(&next)? + 1..].trim_ascii_start();
        if before.ends_with(b"*") || after.starts_with(b"{") || after.starts_with(b"=>") {
            return None;
        }
        calls.push(*word);
    }
    if calls.is_empty() {
        return None;
    }

    let mut out = String::with_capacity(script.len() + LIGHT.len() + calls.len() * 4);
    let mut from = 0;
    for (start, end) in calls {
        out.push_str(&script[from..start]);
        out.push_str(NAME);
        from = end;
    }
    out.push_str(&script[from..]);
    out.push('\n');
    out.push_str(LIGHT);
    Some(out)
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'$') || c >= 0x80
}

/// Where each word of the code starts and ends.
fn words(code: &[u8]) -> Vec<(usize, usize)> {
    let mut words = Vec::new();
    let mut at = 0;
    while at < code.len() {
        let length = code[at..].iter().take_while(|c| is_word(**c)).count();
        if length > 0 {
            words.push((at, at + length));
        }
        at += length.max(1);
    }
    words
}

/// The script with its texts as `0` and its comments as spaces, byte for byte, and where each bracket
/// closes. Nothing when it cannot be read with certainty.
fn code(script: &[u8]) -> Option<(Vec<u8>, HashMap<usize, usize>)> {
    // These end a line for JavaScript, and with it a comment.
    let is_line_end = |at: usize| script[at..].starts_with("\u{2028}".as_bytes()) || script[at..].starts_with("\u{2029}".as_bytes());
    if (0..script.len()).any(|at| is_line_end(at) || script[at] == b'\r' && script.get(at + 1) != Some(&b'\n')) {
        return None;
    }
    let mut out = script.to_vec();
    let mut pairs = HashMap::new();
    // Each open bracket, and whether it is the condition of an `if` or a loop. '`' is a template.
    let mut open: Vec<(u8, usize, bool)> = Vec::new();
    let mut after_condition = false;
    let mut at = 0;
    while at < script.len() {
        let c = script[at];
        let next = script.get(at + 1).copied();
        if matches!(open.last(), Some((b'`', ..))) {
            match (c, next) {
                (b'`', _) => {
                    open.pop();
                    out[at] = b'0';
                    at += 1;
                }
                (b'$', Some(b'{')) => {
                    out[at] = b'0';
                    out[at + 1] = b'(';
                    open.push((b'$', at + 1, false));
                    at += 2;
                }
                _ => {
                    let length = if c == b'\\' { 2 } else { 1 };
                    out.get_mut(at..at + length)?.fill(b'0');
                    at += length;
                }
            }
            continue;
        }
        if c.is_ascii_whitespace() {
            at += 1;
            continue;
        }
        let was_condition = std::mem::take(&mut after_condition);
        match c {
            b'/' if next == Some(b'/') => {
                let length = script[at..].iter().take_while(|c| **c != b'\n').count();
                out[at..at + length].fill(b' ');
                at += length;
                after_condition = was_condition;
            }
            b'/' if next == Some(b'*') => {
                let length = 4 + script[at + 2..].windows(2).position(|end| end == b"*/")?;
                out[at..at + length].fill(b' ');
                at += length;
                after_condition = was_condition;
            }
            b'/' => {
                let before = out[..at].trim_ascii_end();
                let is_pattern = match before.last() {
                    // Both a pattern and a division can follow these.
                    Some(b'}') => return None,
                    Some(b')') if was_condition => return None,
                    Some(b')' | b']') => false,
                    // A division after `i++`, a pattern after `a + +`.
                    Some(b'+' | b'-') if before.ends_with(b"++") || before.ends_with(b"--") => return None,
                    Some(c) if is_word(*c) => {
                        let start = before.iter().rposition(|c| !is_word(*c)).map_or(0, |at| at + 1);
                        // `item.return` is a value, and `of` may be one.
                        if before[..start].trim_ascii_end().ends_with(b".") || &before[start..] == b"of" {
                            return None;
                        }
                        matches!(
                            &before[start..],
                            b"return" | b"typeof" | b"case" | b"in" | b"delete" | b"void" | b"throw" | b"new"
                                | b"else" | b"do" | b"await" | b"yield" | b"instanceof"
                        )
                    }
                    _ => true,
                };
                if is_pattern {
                    let length = pattern(&script[at..])?;
                    out[at..at + length].fill(b'0');
                    at += length;
                } else {
                    at += 1;
                }
            }
            b'"' | b'\'' => {
                let mut end = at + 1;
                while *script.get(end)? != c {
                    if script[end] == b'\n' {
                        return None;
                    }
                    end += if script[end] == b'\\' { 2 } else { 1 };
                }
                out[at..=end].fill(b'0');
                at = end + 1;
            }
            b'`' => {
                open.push((b'`', at, false));
                out[at] = b'0';
                at += 1;
            }
            b'(' | b'[' | b'{' => {
                let before = out[..at].trim_ascii_end();
                let start = before.iter().rposition(|c| !is_word(*c)).map_or(0, |at| at + 1);
                let is_condition = c == b'(' && matches!(&before[start..], b"if" | b"while" | b"for" | b"await");
                open.push((c, at, is_condition));
                at += 1;
            }
            b')' | b']' | b'}' => {
                let (kind, start, is_condition) = open.pop()?;
                match (kind, c) {
                    (b'(', b')') | (b'[', b']') | (b'{', b'}') => after_condition = is_condition,
                    (b'$', b'}') => out[at] = b')',
                    _ => return None,
                }
                pairs.insert(start, at);
                at += 1;
            }
            // A name written with escapes, or an old kind of comment.
            b'\\' | b'#' => return None,
            b'<' if script[at..].starts_with(b"<!--") => return None,
            _ => at += 1,
        }
    }
    open.is_empty().then_some((out, pairs))
}

/// The length of the regular expression at the start of `text`.
fn pattern(text: &[u8]) -> Option<usize> {
    let mut at = 1;
    let mut is_set = false;
    loop {
        match *text.get(at)? {
            b'\n' => return None,
            b'\\' => at += 1,
            b'[' => is_set = true,
            b']' => is_set = false,
            b'/' if !is_set => break,
            _ => {}
        }
        at += 1;
    }
    let flags = text[at + 1..].iter().take_while(|c| c.is_ascii_alphabetic()).count();
    Some(at + 1 + flags)
}

#[cfg(test)]
#[path = "workflow_tests.rs"]
mod tests;
