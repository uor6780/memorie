//! `memorie hook launch`: runs before Claude Code starts a subagent or a workflow. Workflow agents
//! start short too, and a task that names a tool the short type lacks goes to the full one at once.

use crate::{
    connect::changed,
    helpers::{FULL as OWN_FULL, MAIN, SHORT, WHOLE as FULL},
    install::{agent_rules, has_short, short_tools},
    jsonc, workflow,
};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs::File,
    io::{BufRead, BufReader, Read},
    path::Path,
};

const EVENT: &str = "PreToolUse";
const COMMAND: &str = " hook launch";
/// The lists of types and skills come near the start.
const FARTHEST: u64 = 20_000_000;

/// What Claude Code should start instead, or `{}`. It never approves anything by itself.
pub fn launch(input: &str) -> Result<String> {
    let input: Value = serde_json::from_str(input).context("the input is not JSON")?;
    let wanted = match input["tool_name"].as_str() {
        Some("Agent" | "Task") => full(&input)?,
        Some("Workflow") => workflow::light(&input),
        _ => None,
    }
    .filter(|_| is_free(&input));
    Ok(wanted.map_or_else(
        || "{}".to_owned(),
        |wanted| json!({"hookSpecificOutput": {"hookEventName": EVENT, "updatedInput": wanted}}).to_string(),
    ))
}

/// Whether the person lets any type of agent start here. A rule about one type, or an agent that may start
/// only some, was decided for the type that was asked for, so another one would go around it.
fn is_free(input: &Value) -> bool {
    let caller = input["agent_type"].as_str().unwrap_or_default();
    let is_limited = !matches!(caller, "" | FULL | OWN_FULL | MAIN | SHORT);
    !is_limited && !agent_rules(input["cwd"].as_str().map(Path::new))
}

/// The same task for the type with every tool, when it names one that the short type lacks.
fn full(input: &Value) -> Result<Option<Value>> {
    let mut wanted = input["tool_input"].clone();
    let kind = wanted["subagent_type"].as_str().unwrap_or_default();
    if !(kind.is_empty() || kind == SHORT) || !has_short(input["cwd"].as_str().map(Path::new))? {
        return Ok(None);
    }
    let (Some(prompt), Some(chat)) = (wanted["prompt"].as_str(), told(input["transcript_path"].as_str())) else {
        return Ok(None);
    };
    let tools = short_tools()?;
    if !names_a_tool(prompt, &tools) && (tools.contains("Skill") || !names_a_skill(prompt, &chat.skills)) {
        return Ok(None);
    }
    let Some(kind) = [FULL, OWN_FULL].into_iter().find(|kind| chat.types.contains(*kind)) else { return Ok(None) };
    wanted["subagent_type"] = kind.into();
    Ok(Some(wanted))
}

/// What Claude Code told this chat it has. Without a type that has every tool, as in versions before it, or in
/// a chat that does not say, the type that was asked for stays.
#[derive(Default)]
struct Told {
    types: HashSet<String>,
    skills: HashSet<String>,
}

fn told(transcript: Option<&str>) -> Option<Told> {
    let reader = BufReader::new(File::open(transcript?).ok()?.take(FARTHEST));
    let mut told = Told::default();
    for line in reader.split(b'\n').map_while(Result::ok) {
        let line = String::from_utf8_lossy(&line);
        // A chat that went on after an update has them late.
        if !told.types.is_empty() && !told.skills.is_empty() {
            break;
        }
        if !(line.contains("\"agent_listing_delta\"") || line.contains("\"skill_listing\"")) {
            continue;
        }
        let Ok(entry) = serde_json::from_str::<Value>(&line) else { continue };
        let names = |key: &str| entry["attachment"][key].as_array().cloned().unwrap_or_default();
        let text = |value: Value| value.as_str().map(str::to_owned);
        told.types.extend(names("addedTypes").into_iter().filter_map(text));
        told.skills.extend(names("names").into_iter().filter_map(text));
    }
    Some(told)
}

/// The task names a tool that the short type, which has `tools`, lacks.
fn names_a_tool(prompt: &str, tools: &str) -> bool {
    const NAMES: [&str; 9] = [
        "Claude_Browser", "claude-in-chrome", "computer-use", "browser pane", "browser tool", "preview_open",
        "preview_start", "preview_snapshot", "preview_click",
    ];
    let has = |server: &str| tools.contains(&format!("mcp__{server}__"));
    let lacks = |rest: &str| rest.split_once("__").is_none_or(|(server, _)| !has(server));
    prompt.split("mcp__").skip(1).any(lacks) || NAMES.iter().any(|name| prompt.contains(name) && !has(name))
}

/// The task says to use one of the `skills`: as `/name`, next to the word "skill", or by the full name of a plugin's.
fn names_a_skill(prompt: &str, skills: &HashSet<String>) -> bool {
    let is_name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '/' | '.');
    let words: Vec<_> = prompt.split(|c| !is_name(c)).map(|word| word.trim_end_matches(['.', ':'])).filter(|word| !word.is_empty()).collect();
    let is_skill = |word: Option<&&str>| word.is_some_and(|word| skills.contains(word.trim_start_matches('/')));
    words.iter().enumerate().any(|(at, word)| {
        let is_said = matches!(word.to_ascii_lowercase().as_str(), "skill" | "skills");
        let (before, after) = (at.checked_sub(1).and_then(|at| words.get(at)), words.get(at + 1));
        is_said && (is_skill(before) || is_skill(after) || *word == "Skill" && after == Some(&"tool"))
            || (word.starts_with('/') || word.contains(':')) && is_skill(Some(word))
    })
}

// Its place in the settings

fn is_ours(group: &Value) -> bool {
    group["hooks"].as_array().is_some_and(|list| !list.is_empty() && list.iter().all(is_our_hook))
}

fn is_our_hook(hook: &Value) -> bool {
    hook["command"]
        .as_str()
        .and_then(|command| command.strip_suffix(COMMAND))
        .is_some_and(|program| crate::connect::is_program(program.trim_matches(['\'', '"'])))
}

pub(crate) fn has_hook(settings: &Value) -> bool {
    settings["hooks"][EVENT].as_array().is_some_and(|groups| groups.iter().any(is_ours))
}

/// `text` without our hook and every other byte as it was, or nothing when it is not there.
pub(crate) fn without_hook(text: &str) -> Option<String> {
    let settings = jsonc::parse(text).ok()?;
    let clean = if has_hook(&settings) { jsonc::remove_hook(text, EVENT, is_ours)? } else { text.to_owned() };
    // The person may have put one of theirs next to it, in the same group.
    let mut settings = jsonc::parse(&clean).ok()?;
    let mut is_shared = false;
    let groups = settings.pointer_mut("/hooks/PreToolUse").and_then(Value::as_array_mut);
    for list in groups.into_iter().flatten().filter_map(|group| group.get_mut("hooks")?.as_array_mut()) {
        let before = list.len();
        list.retain(|hook| !is_our_hook(hook));
        is_shared |= list.len() < before;
    }
    if is_shared { changed(&clean, &settings).ok() } else { Some(clean).filter(|clean| clean != text) }
}

/// `text` with our hook, once, after the others.
pub(crate) fn with_hook(text: &str, exe: &str) -> Option<String> {
    let clean = without_hook(text);
    let command = format!("{}{COMMAND}", crate::connect::shell_quote(exe));
    let group = json!({
        "matcher": "Agent|Task|Workflow",
        "hooks": [{"type": "command", "command": command, "timeout": 5}],
    });
    let new = jsonc::add_hook(clean.as_deref().unwrap_or(text), EVENT, &group)?;
    has_hook(&jsonc::parse(&new).ok()?).then_some(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_with_limits_keeps_them() {
        for caller in ["reviewer", "Explore"] {
            assert!(!is_free(&json!({"agent_type": caller, "cwd": "/"})), "{caller}");
        }
    }

    #[test]
    fn a_named_tool_needs_the_full_type() {
        let tools = "Read, mcp__ccd_turn__*, mcp__memorie__*, mcp__maps__*";
        for text in ["use mcp__awwwards__x", "take it with the browser pane", "mcp__memorie__a and mcp__b__c"] {
            assert!(names_a_tool(text, tools), "{text}");
        }
        for text in ["use mcp__memorie__memory_map", "ask mcp__maps__find", "test it in the browser", "add a tool to our MCP server"] {
            assert!(!names_a_tool(text, tools), "{text}");
        }
    }

    #[test]
    fn a_named_skill_needs_the_full_type() {
        let skills = ["run", "review", "dataviz", "tools:plan"].map(str::to_owned).into();
        for text in [
            "Run /review on this branch.", "use the `dataviz` skill", "Follow skill: dataviz, then stop", "/run",
            "with tools:plan first", "call the Skill tool",
        ] {
            assert!(names_a_skill(text, &skills), "{text}");
        }
        for text in ["run the tests", "read /run/x and src/review", "review this skill list", "GET /reviews", "a:b", "fix the plan"] {
            assert!(!names_a_skill(text, &skills), "{text}");
        }
    }
}
