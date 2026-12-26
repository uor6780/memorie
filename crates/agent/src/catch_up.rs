//! Keeps what no hook told: words the person typed while the agent worked, answers to its questions, its list of
//! tasks and the end of a chat that was closed in the middle. All of it comes from the agent's own record.

use crate::{hook::first_line, transcript::{self, Chat, Heard}};
use anyhow::Result;
use digest::shorten;
use rusqlite::{OptionalExtension, params};
use std::{
    collections::HashMap,
    fs,
    path::Path,
    time::UNIX_EPOCH,
};
use store::{NewEvent, Store};

/// The tool names of the events. None is a real use of a tool, so nothing reads them as work.
pub(crate) const TODOS: &str = "Todos";
pub(crate) const UNFINISHED: &str = "Unfinished";
/// Enough for one turn; the turns before it were read when they ended.
const TURN_BYTES: u64 = 4 << 20;
/// Read while a new chat waits.
const LEFT_BYTES: u64 = 1 << 20;
/// Chats closed in the middle that a new one looks at.
const LEFT_CHATS: usize = 3;
const TITLE_CHARS: usize = 120;

/// At the end of a turn, before its reply is saved, so that everything stays in the order it was said.
pub(crate) fn turn_ended(store: &Store, session: &str, agent: &str, record: &Path) -> Result<()> {
    let chat = transcript::read_end(record, TURN_BYTES, Some(&store.root));
    store.atomic(|| {
        drop_unfinished(store, session)?;
        keep(store, session, agent, &chat)
    })
}

/// When a chat starts: the ones before it that ended without a reply, because they were closed in the middle.
pub(crate) fn left_open(store: &Store, session: &str, record: &Path) -> Result<()> {
    let Some(folder) = record.parent() else { return Ok(()) };
    let chats: Vec<(String, String)> = store
        .conn
        .prepare_cached("SELECT id, agent FROM sessions WHERE id <> ?1 ORDER BY last_seen DESC LIMIT ?2")?
        .query_map(params![session, LEFT_CHATS as i64], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, agent) in chats {
        let is_name = !id.is_empty() && id.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '-');
        let last: Option<(String, Option<String>, i64)> = store
            .conn
            .prepare_cached("SELECT kind, tool, ts FROM events WHERE session = ?1 ORDER BY id DESC LIMIT 1")?
            .query_row([&id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .optional()?;
        let Some((kind, tool, ts)) = last else { continue };
        let is_known_end = tool.as_deref() == Some(UNFINISHED);
        let path = folder.join(format!("{id}.jsonl"));
        if !is_name || kind == "reply" && !(is_known_end && changed_after(&path, ts)) {
            continue;
        }
        let chat = transcript::read_end(&path, LEFT_BYTES, Some(&store.root));
        store.atomic(|| {
            drop_unfinished(store, &id)?;
            keep(store, &id, &agent, &chat)?;
            if !chat.turn_words.is_empty() {
                add(store, &id, &agent, "reply", Some(UNFINISHED), first_line(&chat.turn_words), &chat.turn_words, chat.last_ts)?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

fn changed_after(path: &Path, ts: i64) -> bool {
    let time = fs::metadata(path).and_then(|found| found.modified()).ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok());
    time.is_some_and(|time| time.as_millis() as i64 > ts + 5_000)
}

fn keep(store: &Store, session: &str, agent: &str, chat: &Chat) -> Result<()> {
    // The same words said twice are two events, and each of them is matched once.
    let mut known: HashMap<String, usize> = HashMap::new();
    let mut bodies = store.conn.prepare_cached("SELECT body FROM events WHERE session = ?1 AND kind = 'prompt'")?;
    for body in bodies.query_map([session], |row| row.get::<_, String>(0))? {
        *known.entry(body?.trim().to_owned()).or_default() += 1;
    }
    for Heard { text, tool, ts } in &chat.heard {
        let text = digest::redact(text);
        let text = text.trim();
        match known.get_mut(text).filter(|left| **left > 0) {
            Some(left) => *left -= 1,
            None => add(store, session, agent, "prompt", *tool, first_line(text), text, *ts)?,
        }
    }
    let Some(todos) = &chat.todos else { return Ok(()) };
    let todos = digest::redact(todos);
    let old: Option<i64> = store
        .conn
        .prepare_cached("SELECT id FROM events WHERE session = ?1 AND tool = ?2 LIMIT 1")?
        .query_row([session, TODOS], |row| row.get(0))
        .optional()?;
    match old {
        Some(id) => {
            store.conn.prepare_cached("UPDATE events SET body = ?2 WHERE id = ?1")?.execute(params![id, todos])?;
            Ok(())
        }
        None => add(store, session, agent, "tool", Some(TODOS), "List of tasks of the chat", &todos, chat.last_ts),
    }
}

/// The chat went on after all.
fn drop_unfinished(store: &Store, session: &str) -> Result<()> {
    let ids: Vec<i64> = store
        .conn
        .prepare_cached("SELECT id FROM events WHERE session = ?1 AND kind = 'reply' AND tool = ?2")?
        .query_map([session, UNFINISHED], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for id in ids {
        store.drop_chunks("chat", &id.to_string())?;
        store.conn.execute("DELETE FROM events WHERE id = ?1", [id])?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn add(store: &Store, session: &str, agent: &str, kind: &str, tool: Option<&str>, title: &str, body: &str, ts: i64) -> Result<()> {
    let id = store.add_event(&NewEvent {
        session: session.to_owned(),
        agent: agent.to_owned(),
        kind: kind.to_owned(),
        tool: tool.map(str::to_owned),
        path: None,
        title: shorten(&digest::redact(title), TITLE_CHARS),
        body: digest::redact(body),
    })?;
    // It happened then, not now.
    if ts > 0 {
        store.conn.prepare_cached("UPDATE events SET ts = ?2 WHERE id = ?1")?.execute(params![id, ts])?;
    }
    Ok(())
}
