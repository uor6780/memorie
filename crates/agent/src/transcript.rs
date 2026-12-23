//! Reads what happened in a chat from Claude Code's own record of it, without AI.
//! The format is not documented, so everything here is optional: what is not understood is skipped.

use serde_json::Value;
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

/// A record can reach hundreds of megabytes; the end of it is what counts.
const TAIL_BYTES: u64 = 24 << 20;
/// Longer lines hold images or whole files.
const LINE_BYTES: usize = 2 << 20;

/// A tool call of the chat.
#[derive(Debug, Clone, Default)]
pub(crate) struct Step {
    pub tool: String,
    pub input: Value,
    /// Unknown when the chat stopped before the result.
    pub ok: Option<bool>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Chat {
    /// What the person wrote, the oldest first.
    pub prompts: Vec<String>,
    pub steps: Vec<Step>,
    /// The last thing the agent said.
    pub last_words: String,
}

pub(crate) fn read(path: &Path) -> Chat {
    tail(path).map(|text| parse(&text)).unwrap_or_default()
}

fn tail(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let size = file.metadata().ok().filter(|found| found.is_file())?.len();
    let from = size.saturating_sub(TAIL_BYTES);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = Vec::new();
    file.take(TAIL_BYTES).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    if from == 0 {
        return Some(text);
    }
    // The first line is cut.
    text.split_once('\n').map(|(_, rest)| rest.to_owned())
}

fn parse(text: &str) -> Chat {
    let mut chat = Chat::default();
    let mut calls: HashMap<String, usize> = HashMap::new();
    for line in text.lines() {
        let is_turn = line.contains("\"type\":\"user\"") || line.contains("\"type\":\"assistant\"");
        if !is_turn || line.len() > LINE_BYTES {
            continue;
        }
        let Ok(entry) = serde_json::from_str::<Value>(line) else { continue };
        if entry["isSidechain"] == true || entry["isMeta"] == true || entry["isCompactSummary"] == true {
            continue;
        }
        let content = &entry["message"]["content"];
        let blocks = content.as_array().map(Vec::as_slice).unwrap_or_default();
        match entry["type"].as_str() {
            Some("assistant") => {
                for block in blocks {
                    if block["type"] == "text" {
                        let words = block["text"].as_str().unwrap_or_default().trim();
                        if !words.is_empty() {
                            chat.last_words = words.to_owned();
                        }
                    } else if block["type"] == "tool_use" {
                        if let Some(id) = block["id"].as_str() {
                            calls.insert(id.to_owned(), chat.steps.len());
                        }
                        let tool = block["name"].as_str().unwrap_or_default().to_owned();
                        chat.steps.push(Step { tool, input: block["input"].clone(), ok: None });
                    }
                }
            }
            Some("user") => {
                for block in blocks.iter().filter(|block| block["type"] == "tool_result") {
                    let step = block["tool_use_id"].as_str().and_then(|id| calls.get(id));
                    if let Some(step) = step.and_then(|at| chat.steps.get_mut(*at)) {
                        step.ok = Some(block["is_error"] != true);
                    }
                }
                let words: Vec<&str> = match content.as_str() {
                    Some(words) => vec![words],
                    None => blocks.iter().filter(|block| block["type"] == "text").filter_map(|block| block["text"].as_str()).collect(),
                };
                let words = words.join("\n");
                if is_from_person(&words) && entry["origin"]["kind"].as_str().is_none_or(|kind| kind == "human") {
                    chat.prompts.push(words.trim().to_owned());
                }
            }
            _ => {}
        }
    }
    chat
}

/// Agents send some of their own messages as if the person had written them.
pub(crate) fn is_from_person(prompt: &str) -> bool {
    const OWN: [&str; 9] = [
        "<task-notification", "<command-", "<local-command", "<system-reminder", "<bash-", "<teammate-message",
        "<agent-message", "[Request interrupted", "This session is being continued from a previous conversation",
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
        let chat = parse(&text);
        assert_eq!(chat.prompts, ["Fix it"]);
        assert_eq!(chat.last_words, "On it");
        assert_eq!((chat.steps[0].ok, chat.steps[1].ok), (Some(false), None));
        assert!(read(Path::new("/dev/null")).prompts.is_empty());
        assert!(read(Path::new("/missing")).steps.is_empty());
    }
}
