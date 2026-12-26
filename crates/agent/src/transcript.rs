//! Reads what happened in a chat from Claude Code's own record of it, without AI.
//! The format is not documented, so everything here is optional: what is not understood is skipped.

use crate::begin::Place;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::Path,
};

/// A record can reach hundreds of megabytes; the end of it is what counts.
pub(crate) const TAIL_BYTES: u64 = 24 << 20;
/// Holds the first message of a longer one.
const HEAD_BYTES: u64 = 256 << 10;
/// Longer lines hold images or whole files.
const LINE_BYTES: usize = 2 << 20;
/// The end of a result says how it went.
const RESULT_CHARS: usize = 3_000;

/// A tool call of the chat.
#[derive(Debug, Clone, Default)]
pub(crate) struct Step {
    pub tool: String,
    pub input: Value,
    /// Unknown when the chat stopped before the result.
    pub ok: Option<bool>,
    /// The end of the result.
    pub result: String,
    /// The folder of the chat then.
    pub cwd: String,
    pub ts: i64,
}

/// Something the person said.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Heard {
    pub text: String,
    /// The tool that asked for it. Then the text holds the agent's question too.
    pub tool: Option<&'static str>,
    /// In milliseconds; 0 when the record does not say.
    pub ts: i64,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Chat {
    /// What the person wrote, the oldest first, also while the agent worked, and the answers to its questions.
    pub heard: Vec<Heard>,
    pub steps: Vec<Step>,
    /// The last thing the agent said.
    pub last_words: String,
    /// The last thing the agent said since the person last spoke.
    pub turn_words: String,
    /// The agent's list of tasks as it left it, one per line.
    pub todos: Option<String>,
    pub last_ts: i64,
    /// The background work whose end the agent was told of, by its id.
    pub finished: HashSet<String>,
    /// What the last call sent, in tokens.
    pub size: u64,
    /// The record is so long that its middle was not read.
    pub is_cut: bool,
}

/// What was said and done in the project at `root`.
pub(crate) fn read(path: &Path, root: &Path) -> Chat {
    read_end(path, TAIL_BYTES, Some(root))
}

/// Whether a line of the record was written in the project at `root`. A chat may go from one project to another, and
/// each line says where it was: what belongs to another folder, or does not say, is left out. Without a root every line
/// counts: only for what goes back to that same chat and is not kept.
fn in_project(root: Option<&Path>) -> impl FnMut(&Value) -> bool {
    let mut seen: HashMap<String, bool> = HashMap::new();
    move |entry| {
        let Some(root) = root else { return true };
        let Some(folder) = entry["cwd"].as_str() else { return false };
        *seen.entry(folder.to_owned()).or_insert_with(|| Place::of(Some(folder), root) == Place::Here)
    }
}

/// Only the last `bytes` of the record.
pub(crate) fn read_end(path: &Path, bytes: u64, root: Option<&Path>) -> Chat {
    tail(path, bytes).map(|text| parse(&text, false, &mut in_project(root))).unwrap_or_default()
}

/// The last tool calls, wherever they were made. Nothing of them is to be kept.
pub(crate) fn steps(path: &Path, bytes: u64) -> Vec<Step> {
    tail(path, bytes).map(|text| parse(&text, false, &mut |_| true).steps).unwrap_or_default()
}

/// The record of a subagent, where the one who speaks is the agent that called it.
pub(crate) fn read_subagent(path: &Path, root: Option<&Path>) -> Chat {
    read_both_ends(path, true, TAIL_BYTES, root)
}

/// The end, and before it the messages at the beginning, which say what the work is.
pub(crate) fn read_both_ends(path: &Path, of_subagent: bool, limit: u64, root: Option<&Path>) -> Chat {
    let mut is_here = in_project(root);
    let mut chat = tail(path, limit).map(|text| parse(&text, of_subagent, &mut is_here)).unwrap_or_default();
    let cut = fs::metadata(path).map(|about| about.len().saturating_sub(limit)).unwrap_or_default();
    if cut > 0 {
        let mut bytes = Vec::new();
        let read = File::open(path).and_then(|file| file.take(HEAD_BYTES.min(cut)).read_to_end(&mut bytes));
        let text = String::from_utf8_lossy(&bytes);
        if read.is_ok() && let Some((text, _)) = text.rsplit_once('\n') {
            chat.heard.splice(..0, parse(text, of_subagent, &mut is_here).heard);
        }
        chat.is_cut = true;
    }
    chat
}

fn tail(path: &Path, limit: u64) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let size = file.metadata().ok().filter(|found| found.is_file())?.len();
    let from = size.saturating_sub(limit);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    if from == 0 {
        return Some(text);
    }
    // The first line is cut.
    text.split_once('\n').map(|(_, rest)| rest.to_owned())
}

fn parse(text: &str, of_subagent: bool, is_here: &mut dyn FnMut(&Value) -> bool) -> Chat {
    let mut chat = Chat::default();
    let mut calls: HashMap<String, usize> = HashMap::new();
    for line in text.lines() {
        let is_turn = ["\"type\":\"user\"", "\"type\":\"assistant\"", "\"queued_command\""].iter().any(|kind| line.contains(kind));
        if !is_turn || line.len() > LINE_BYTES {
            continue;
        }
        let Ok(entry) = serde_json::from_str::<Value>(line) else { continue };
        let from_caller = of_subagent && entry["origin"]["kind"] == "coordinator";
        if entry["isSidechain"] == true && !of_subagent || entry["isMeta"] == true && !from_caller || entry["isCompactSummary"] == true || !is_here(&entry) {
            continue;
        }
        let ts = entry["timestamp"].as_str().and_then(millis).unwrap_or_default();
        chat.last_ts = chat.last_ts.max(ts);
        let content = &entry["message"]["content"];
        let blocks = content.as_array().map(Vec::as_slice).unwrap_or_default();
        match entry["type"].as_str() {
            Some("assistant") => {
                let used = |key: &str| entry["message"]["usage"][key].as_u64().unwrap_or_default();
                let size = used("input_tokens") + used("cache_creation_input_tokens") + used("cache_read_input_tokens");
                if size > 0 {
                    chat.size = size;
                }
                for block in blocks {
                    if block["type"] == "text" {
                        let words = block["text"].as_str().unwrap_or_default().trim();
                        if !words.is_empty() {
                            chat.last_words = words.to_owned();
                            chat.turn_words = words.to_owned();
                        }
                    } else if block["type"] == "tool_use" {
                        if let Some(id) = block["id"].as_str() {
                            // The last ones are written again after a compaction.
                            if calls.contains_key(id) {
                                continue;
                            }
                            calls.insert(id.to_owned(), chat.steps.len());
                        }
                        let tool = block["name"].as_str().unwrap_or_default().to_owned();
                        if tool == "TodoWrite" {
                            chat.todos = todos(&block["input"]);
                        }
                        let cwd = entry["cwd"].as_str().unwrap_or_default().to_owned();
                        chat.steps.push(Step { tool, input: block["input"].clone(), cwd, ts, ..Step::default() });
                    }
                }
            }
            Some("user") => {
                for block in blocks.iter().filter(|block| block["type"] == "tool_result") {
                    let step = block["tool_use_id"].as_str().and_then(|id| calls.get(id));
                    let Some(step) = step.and_then(|at| chat.steps.get_mut(*at)) else { continue };
                    let is_error = block["is_error"] == true;
                    step.ok = Some(!is_error);
                    step.result = end_of(&block["content"]);
                    if step.tool == QUESTION {
                        chat.heard.extend(answers(&entry["toolUseResult"]["answers"], ts));
                    } else if is_error && let Some(text) = refusal(block) {
                        chat.heard.push(Heard { text, tool: None, ts });
                    }
                }
                let words: Vec<&str> = match content.as_str() {
                    Some(words) => vec![words],
                    None => blocks.iter().filter(|block| block["type"] == "text").filter_map(|block| block["text"].as_str()).collect(),
                };
                let words = words.join("\n");
                if words.trim_start().starts_with("<task-notification") {
                    chat.finished.extend(ended(&words));
                }
                if is_from_person(&words) && (from_caller || entry["origin"]["kind"].as_str().is_none_or(|kind| kind == "human")) {
                    chat.heard.push(Heard { text: words.trim().to_owned(), tool: None, ts });
                    chat.turn_words.clear();
                }
            }
            Some("attachment") => {
                let sent = &entry["attachment"];
                let words = sent["prompt"].as_str().unwrap_or_default();
                if words.starts_with("<task-notification") {
                    chat.finished.extend(ended(words));
                }
                let is_heard = if of_subagent { sent["commandMode"] != "task-notification" } else { sent["commandMode"] == "prompt" && sent["origin"]["kind"] == "human" };
                if sent["type"] == "queued_command" && is_heard && is_from_person(words) {
                    chat.heard.push(Heard { text: words.trim().to_owned(), tool: None, ts });
                }
            }
            _ => {}
        }
    }
    chat
}

/// The background work that a notice of the agent says is over.
fn ended(notice: &str) -> Option<String> {
    let of = |tag: &str| Some(notice.split_once(&format!("<{tag}>"))?.1.split_once('<')?.0.trim().to_owned());
    // One without a state is only news of work that goes on.
    of("status").filter(|status| status != "running").and_then(|_| of("task-id"))
}

fn end_of(content: &Value) -> String {
    let parts = content.as_array().map(Vec::as_slice).unwrap_or_default();
    let text = match content.as_str() {
        Some(text) => text.to_owned(),
        None => parts.iter().filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join("\n"),
    };
    let from = text.char_indices().rev().nth(RESULT_CHARS - 1).map_or(0, |(at, _)| at);
    text[from..].to_owned()
}

const QUESTION: &str = "AskUserQuestion";

/// Each question of the agent with the person's answer.
fn answers(answers: &Value, ts: i64) -> Vec<Heard> {
    let Some(answers) = answers.as_object() else { return Vec::new() };
    let answer = |(question, answer): (&String, &Value)| {
        let answer = answer.as_str().map(str::trim).filter(|answer| !answer.is_empty())?;
        Some(Heard { text: format!("Question: {}\nAnswer: {answer}", question.trim()), tool: Some(QUESTION), ts })
    };
    answers.iter().filter_map(answer).collect()
}

/// What the person wrote when refusing a step of the agent. The sentences around it are Claude Code's.
fn refusal(result: &Value) -> Option<String> {
    let text = result["content"].as_str().or_else(|| result["content"][0]["text"].as_str())?;
    let said = text.strip_prefix("The user doesn't want to proceed with this tool use.")?.split_once("the user said:\n")?.1;
    let said = said.split("\n\nNote: The user's next message").next().unwrap_or(said).trim();
    (!said.is_empty()).then(|| said.to_owned())
}

fn todos(input: &Value) -> Option<String> {
    let lines: Vec<String> = input["todos"]
        .as_array()?
        .iter()
        .filter_map(|todo| {
            let mark = match todo["status"].as_str() {
                Some("completed") => "[x]",
                Some("in_progress") => "[>]",
                _ => "[ ]",
            };
            Some(format!("{mark} {}", todo["content"].as_str()?.split_whitespace().collect::<Vec<_>>().join(" ")))
        })
        .collect();
    Some(lines.join("\n"))
}

/// A time such as `2026-01-31T10:20:30.456Z` in milliseconds.
pub(crate) fn millis(time: &str) -> Option<i64> {
    let number = |from: usize, to: usize| time.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    // Days since 1970, counting years from March so that a leap day is the last one.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day - 1 - 719_468;
    Some((((days * 24 + hour) * 60 + minute) * 60 + second) * 1_000 + number(20, 23).unwrap_or(0))
}

/// Agents send some of their own messages as if the person had written them.
pub(crate) fn is_from_person(prompt: &str) -> bool {
    const OWN: [&str; 11] = [
        "<task-notification", "<command-", "<local-command", "<system-reminder", "<bash-", "<teammate-message",
        "<agent-message", "<cross-session-message", "<scheduled-task", "[Request interrupted", "This session is being continued from a previous conversation",
    ];
    let prompt = prompt.trim_start();
    !prompt.is_empty() && !OWN.iter().any(|start| prompt.starts_with(start))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_calls_results_and_words() {
        let lines = [
            json!({"type": "user", "message": {"content": "Fix it"}, "origin": {"kind": "human"}}),
            json!({"type": "user", "message": {"content": "<task-notification>x"}}),
            json!({"type": "user", "isCompactSummary": true, "message": {"content": "summary"}}),
            json!({"type": "assistant", "isSidechain": true, "message": {"content": [{"type": "text", "text": "side"}]}}),
            json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "On it"},
                {"type": "tool_use", "id": "a", "name": "Bash", "input": {"command": "make"}},
                {"type": "tool_use", "id": "b", "name": "Read", "input": {"file_path": "x"}}]}}),
            json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "a", "is_error": true}]}}),
        ];
        let text = lines.map(|line| line.to_string()).join("\n") + "\nnot json \"type\":\"user\"";
        let chat = parse(&text, false, &mut |_| true);
        assert_eq!(chat.heard, [Heard { text: "Fix it".into(), ..Default::default() }]);
        assert_eq!(chat.last_words, "On it");
        assert_eq!((chat.steps[0].ok, chat.steps[1].ok), (Some(false), None));
        assert!(read(Path::new("/dev/null"), Path::new("/")).heard.is_empty());
        assert!(read(Path::new("/missing"), Path::new("/")).steps.is_empty());
    }
    #[test]
    fn hears_the_person_outside_of_prompts() {
        let ask = |id: &str, tool: &str| json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": id, "name": tool,
            "input": {"todos": [{"content": "Write the  mail", "status": "in_progress"}, {"content": "Send", "status": "pending"}]}}]}});
        let refused = "The user doesn't want to proceed with this tool use. The tool use was rejected. To tell you how to proceed, \
                       the user said:\nuse tabs\n\nNote: The user's next message may contain a correction.";
        let queued = |kind: &str, words: &str| json!({"type": "attachment", "timestamp": "2026-01-31T10:20:30.456Z",
            "attachment": {"type": "queued_command", "commandMode": "prompt", "prompt": words, "origin": {"kind": kind}}});
        let lines = [
            json!({"type": "user", "message": {"content": "Go"}}),
            json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "Half way"}]}}),
            queued("human", "Also in blue"),
            queued("peer", "from an agent"),
            ask("q", "AskUserQuestion"),
            json!({"type": "user", "toolUseResult": {"answers": {"Which one?": "The second"}},
                "message": {"content": [{"type": "tool_result", "tool_use_id": "q", "content": "ok"}]}}),
            ask("e", "Edit"),
            json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "e", "is_error": true, "content": refused}]}}),
            ask("t", "TodoWrite"),
        ];
        let chat = parse(&lines.map(|line| line.to_string()).join("\n"), false, &mut |_| true);
        let heard: Vec<_> = chat.heard.iter().map(|heard| (heard.text.as_str(), heard.tool)).collect();
        let answer = ("Question: Which one?\nAnswer: The second", Some("AskUserQuestion"));
        assert_eq!(heard, [("Go", None), ("Also in blue", None), answer, ("use tabs", None)]);
        assert_eq!(chat.heard[1].ts, 1_769_854_830_456);
        assert_eq!(chat.turn_words, "Half way");
        assert_eq!(chat.todos.as_deref(), Some("[>] Write the mail\n[ ] Send"));
        assert_eq!(millis("2024-02-29T00:00:00Z"), Some(1_709_164_800_000));
    }
}
