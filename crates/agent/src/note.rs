//! The note an agent keeps about its own chat: goals, rules and decisions, in the user's words.
//! It comes back after a compaction, so the summary only has to hold the facts the note lacks.
//! Every text here is paid again on each later call, so none may grow.

use anyhow::{Result, ensure};
use rusqlite::{OptionalExtension, params};
use serde_json::Value;
use std::{env, path::Path};
use store::{NewEvent, Store};

/// The kind that `memory_note` takes for it.
pub const KIND: &str = "session";
/// The tool name of its event. It is not a real tool, so nothing reads it as work.
const TOOL: &str = "SessionNote";
/// The most a note may hold: about 700 tokens.
const NOTE_CHARS: usize = 2_500;
const NAME_CHARS: usize = 40;
/// A note is offered to the next chat for this long.
const RECENT_MS: i64 = 2 * 60 * 60 * 1_000;

const SEARCH: &str = "Memorie: look up what the summary lacks with memory_search.";
const SUMMARY: &str = "Override the default sections. The note below comes back whole after this compaction: repeat none of it.
Write only what it lacks and later work needs, one per line: facts with exact values and names, failures with their \
error, what is done, the next step. Copy every still valid line of an earlier summary. At most 350 words, no analysis, \
no file contents.";

/// Adds lines to the note of a chat. A line `Name: text` replaces the one with the same name, and `Name:` drops it.
/// Returns the whole note.
pub fn save(store: &Store, session: &str, agent: &str, lines: &str) -> Result<String> {
    ensure!(!session.is_empty(), "this chat has no id, so its note cannot be kept; use kind 'decision'");
    let lines = digest::clean(lines);
    store.atomic(|| {
        let known = find(store, session)?;
        let old: Vec<&str> = known.iter().flat_map(|(_, text)| text.lines()).collect();
        let mut note: Vec<Option<String>> = old.iter().map(|line| Some((*line).to_owned())).collect();
        for line in lines.lines().map(|line| line.trim().trim_start_matches("- ")).filter(|line| !line.is_empty()) {
            let same: Vec<usize> = (0..old.len()).filter(|&at| name(old[at]) == name(line)).collect();
            if line.ends_with(':') {
                same.iter().for_each(|&at| note[at] = None);
            } else if let [at] = same[..] && note[at].as_deref() == Some(old[at]) {
                note[at] = Some(line.to_owned());
            } else if !note.iter().flatten().any(|other| other == line) {
                // Two items with one name: keeping both loses nothing.
                note.push(Some(line.to_owned()));
            }
        }
        let note: Vec<String> = note.into_iter().flatten().collect();
        let text = note.join("\n");
        let size = text.chars().count();
        ensure!(
            size <= NOTE_CHARS,
            "the note would have {size} characters and {NOTE_CHARS} fit; drop lines with `Name:`. Nothing was saved"
        );
        match known {
            Some((id, _)) => {
                store
                    .conn
                    .prepare_cached("UPDATE events SET body = ?2, ts = ?3 WHERE id = ?1")?
                    .execute(params![id, text, store::now()])?;
            }
            None if text.is_empty() => {}
            None => {
                store.add_event(&NewEvent {
                    session: session.to_owned(),
                    agent: agent.to_owned(),
                    kind: "tool".to_owned(),
                    tool: Some(TOOL.to_owned()),
                    path: None,
                    title: "Goal, rules and decisions of the chat".to_owned(),
                    body: text.clone(),
                })?;
            }
        }
        Ok(text)
    })
}

/// The same from the connector, which only knows the chat it was started in. After `/clear` that is an older one,
/// whose note must not change: then [`after_note`] is the only one that saves.
pub fn save_from_connector(store: &Store, session: &str, agent: &str, lines: &str) -> Result<()> {
    let is_left: bool = store
        .conn
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM sessions old JOIN sessions new ON new.started > old.last_seen
             WHERE old.id = ?1 AND new.id <> ?1)",
        )?
        .query_row([session], |row| row.get(0))?;
    if is_left {
        // Checked all the same, so that the agent hears about a note that does not fit.
        ensure!(lines.chars().count() <= NOTE_CHARS, "the note is over {NOTE_CHARS} characters; nothing was saved");
        return Ok(());
    }
    save(store, session, agent, lines).map(drop)
}

/// `memorie note --session 'Name: text' ...`. It is chained to other commands of the agent, so it never fails.
pub fn command(root: &Path, lines: &[String]) -> String {
    let chat = env::var("CLAUDE_CODE_SESSION_ID").unwrap_or_default();
    let kept = Store::open(root).and_then(|store| save(&store, &chat, "claude", &lines.join("\n")));
    match kept {
        Ok(_) => "Noted.".to_owned(),
        Err(error) => format!("Memorie did not keep the note, go on without it: {error:#}"),
    }
}

/// PostToolUse of `memory_note`: the hook always knows the right chat. Saving the same lines twice changes nothing.
pub fn after_note(store: &Store, agent: &str, input: &Value) -> Result<()> {
    let arguments = &input["tool_input"];
    if of_subagent(input) || arguments["kind"] != KIND {
        return Ok(());
    }
    if let (Some(session), Some(lines)) = (input["session_id"].as_str(), arguments["text"].as_str()) {
        save(store, session, agent, lines)?;
    }
    Ok(())
}

/// PreCompact: plain text that becomes the instructions of the summary. Empty without a note, which leaves the
/// summary as it was.
pub fn before_compaction(store: &Store, input: &Value) -> Result<String> {
    if of_subagent(input) {
        return Ok(String::new());
    }
    Ok(written(store, input)?.map(|text| format!("{SUMMARY}\n<note>\n{text}\n</note>")).unwrap_or_default())
}

/// SessionStart with the source `compact`.
pub fn after_compaction(store: &Store, input: &Value) -> Result<String> {
    Ok(match written(store, input)? {
        Some(text) => format!("Your note of this chat (`memorie note --session 'Name: text'` changes a line):\n{text}\n{SEARCH}"),
        None => SEARCH.to_owned(),
    })
}

/// SessionStart with the source `clear`: one line, when another chat of this folder left a note not long ago.
pub fn after_clear(store: &Store, input: &Value) -> Result<Option<String>> {
    let last: Option<i64> = store
        .conn
        .prepare_cached(
            "SELECT id FROM events WHERE tool = ?1 AND session <> ?2 AND ts >= ?3 AND body <> '' ORDER BY ts DESC LIMIT 1",
        )?
        .query_row(
            params![TOOL, input["session_id"].as_str().unwrap_or_default(), store::now() - RECENT_MS],
            |row| row.get(0),
        )
        .optional()?;
    Ok(last.map(|id| {
        format!("Memorie: only if the user goes on with the last chat, its goal and rules are in memory_open event:{id}.")
    }))
}

fn find(store: &Store, session: &str) -> Result<Option<(i64, String)>> {
    Ok(store
        .conn
        .prepare_cached("SELECT id, body FROM events WHERE session = ?1 AND tool = ?2 LIMIT 1")?
        .query_row([session, TOOL], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?)
}

/// The note of the chat a hook speaks of, unless it is empty.
fn written(store: &Store, input: &Value) -> Result<Option<String>> {
    let note = find(store, input["session_id"].as_str().unwrap_or_default())?;
    Ok(note.map(|(_, text)| text).filter(|text| !text.is_empty()))
}

/// A subagent has a context of its own, but its hooks carry the chat's id and record.
fn of_subagent(input: &Value) -> bool {
    input["agent_id"].as_str().is_some_and(|id| !id.is_empty())
}

/// What makes two lines the same item. A line without a short name is only the same as itself.
fn name(line: &str) -> String {
    // The colon of an address or a time is not one of these.
    match line.split_once(": ").or_else(|| line.strip_suffix(':').map(|name| (name, ""))) {
        Some((name, _)) if name.chars().count() <= NAME_CHARS => name.trim().to_lowercase(),
        _ => line.to_lowercase(),
    }
}

#[cfg(test)]
#[path = "note_tests.rs"]
mod tests;
