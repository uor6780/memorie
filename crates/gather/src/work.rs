//! Where the work of a project stands: the chat to carry on with. A question asked in between, or a small task,
//! does not take the place of work that was left open.

use anyhow::Result;
use rusqlite::{OptionalExtension, params};
use std::collections::{HashMap, HashSet};
use store::{FileRow, Store};

/// Chats looked at, the newest first.
const CHATS: usize = 8;
/// More changes than this in one chat are a checkout or a formatter, not what somebody was working on.
const MAX_CHANGED: usize = 60;
/// What is left of more than that: the last ones, when they were written one after another.
const LAST_CHANGED: usize = 12;
/// A chat that changed this many files is no side task.
const MAIN_FILES: usize = 3;
/// Files written right after the last thing saved of a chat are still its own.
const AFTER: i64 = 60_000;
/// How a chat that was cut off is saved, and the agent's own list of tasks.
const UNFINISHED: &str = "Unfinished";
const TASKS: &str = "Todos";

pub struct Work {
    pub session: String,
    /// What it changed, with the time.
    pub changed: HashMap<String, i64>,
}

struct Chat {
    session: String,
    from: i64,
    to: i64,
    /// It used a tool, so it may have changed something.
    is_busy: bool,
}

/// The chat whose work goes on, other than `current`: the newest that left something open which no later one tells
/// of, or else the newest that changed files.
pub fn main(store: &Store, files: &[FileRow], current: Option<&str>) -> Result<Option<Work>> {
    let mut newest: Option<(Work, String)> = None;
    let mut bigger: Option<Work> = None;
    let mut later = String::new();
    let mut until = i64::MAX;
    for chat in chats(store, current)? {
        let changed = if chat.is_busy { changed(store, files, &chat, until)? } else { HashMap::new() };
        until = until.min(chat.from);
        let said = spoken(store, &chat.session, &changed)?;
        let session = chat.session.clone();
        if !changed.is_empty() {
            let work = Work { session: chat.session, changed };
            if left_open(store, &work.session)?.is_some_and(|open| !is_told(&later, &open)) {
                return Ok(Some(work));
            }
            match &newest {
                None => newest = Some((work, said.clone())),
                // Nobody said that something is left. A single change elsewhere is still not where the work was.
                Some((last, _)) if bigger.is_none() && work.changed.len() >= MAIN_FILES && is_aside(store, last, &work)? => bigger = Some(work),
                Some(_) => {}
            }
        }
        // A request that nobody has worked on yet, such as the one being answered, tells of nothing done.
        if chat.is_busy || last(store, &session, "reply")?.is_some() {
            later += &said;
        }
    }
    Ok(bigger.or(newest.map(|(work, _)| work)))
}

/// One request that changed one file, which the work before it had nothing to do with.
fn is_aside(store: &Store, small: &Work, big: &Work) -> Result<bool> {
    let place = |path: &str| path.rsplit_once('/').map_or("", |(folder, _)| folder).to_owned();
    let is_near = |path: &String| big.changed.contains_key(path) || !place(path).is_empty() && big.changed.keys().any(|other| place(other) == place(path));
    if small.changed.len() != 1 || small.changed.keys().any(is_near) {
        return Ok(false);
    }
    let asked: i64 = store
        .conn
        .prepare_cached("SELECT COUNT(*) FROM events WHERE session = ?1 AND kind = 'prompt'")?
        .query_row([&small.session], |row| row.get(0))?;
    Ok(asked <= 1)
}

fn chats(store: &Store, current: Option<&str>) -> Result<Vec<Chat>> {
    // From one chat to the one before it, so that a large memory is not read whole.
    let mut before = store.conn.prepare_cached("SELECT id, session FROM events WHERE id < ?1 ORDER BY id DESC")?;
    let mut span = store.conn.prepare_cached(
        "SELECT MIN(ts), MAX(ts), MIN(id), MAX(kind = 'tool') OR EXISTS (SELECT 1 FROM edits WHERE session = ?1) FROM events WHERE session = ?1",
    )?;
    let mut seen: HashSet<String> = current.map(str::to_owned).into_iter().collect();
    let mut chats = Vec::new();
    let mut from = i64::MAX;
    while chats.len() < CHATS {
        let mut found = None;
        let mut rows = before.query([from])?;
        while let Some(row) = rows.next()? {
            let session: String = row.get(1)?;
            if !seen.contains(&session) {
                found = Some((row.get(0)?, session));
                break;
            }
        }
        let Some((id, session)) = found else { break };
        from = id;
        let chat = span.query_row([&session], |row| Ok(Chat { session: session.clone(), from: row.get(0)?, to: row.get(1)?, is_busy: row.get(3)? }))?;
        seen.insert(session);
        chats.push(chat);
    }
    Ok(chats)
}

/// What it edited, and what was written while it was at work: commands change files too, and only the time of the
/// file tells that.
fn changed(store: &Store, files: &[FileRow], chat: &Chat, until: i64) -> Result<HashMap<String, i64>> {
    let mut query = store.conn.prepare_cached("SELECT path, MAX(ts) FROM edits WHERE session = ?1 GROUP BY path")?;
    let edited: HashMap<String, i64> = query.query_map([&chat.session], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    // What the chat after it wrote is not its own.
    let to = (chat.to + AFTER).min(until.max(chat.to));
    let changed: HashMap<String, i64> = files
        .iter()
        .filter_map(|file| {
            let when = file.last_change_ts.unwrap_or_default().max(file.mtime);
            // The memory may keep a time a millisecond early. More room would take in a project made just before.
            let is_then = (chat.from - 2..=to).contains(&when);
            let when = if is_then { Some(when) } else { edited.get(&file.path).copied() };
            when.map(|when| (file.path.clone(), when))
        })
        .collect();
    if changed.len() <= MAX_CHANGED {
        return Ok(changed);
    }
    // Written all at once by a program, or one after another in a long chat: then the last ones tell where it was.
    let mut last: Vec<(String, i64)> = changed.into_iter().collect();
    last.sort_by(|one, other| other.1.cmp(&one.1).then_with(|| one.0.cmp(&other.0)));
    last.truncate(LAST_CHANGED);
    let is_work = last[0].1 - last[last.len() - 1].1 > 60_000;
    Ok(if is_work { last.into_iter().collect() } else { HashMap::new() })
}

fn last(store: &Store, session: &str, kind: &str) -> Result<Option<(i64, String)>> {
    Ok(store
        .conn
        .prepare_cached("SELECT id, body FROM events WHERE session = ?1 AND kind = ?2 AND tool IS NOT ?3 ORDER BY id DESC LIMIT 1")?
        .query_row(params![session, kind, UNFINISHED], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?)
}

/// What a chat did not finish: a request without an answer, tasks of its own list, or what its last reply says is left.
fn left_open(store: &Store, session: &str) -> Result<Option<String>> {
    let asked = last(store, session, "prompt")?;
    let reply = last(store, session, "reply")?;
    if let Some((id, text)) = asked
        && reply.as_ref().is_none_or(|(answered, _)| *answered < id)
    {
        // Pasted text may be long. How it begins tells enough.
        return Ok(Some(text.chars().take(400).collect()));
    }
    let list: Option<String> = store
        .conn
        .prepare_cached("SELECT body FROM events WHERE session = ?1 AND kind = 'tool' AND tool = ?2 ORDER BY id DESC LIMIT 1")?
        .query_row([session, TASKS], |row| row.get(0))
        .optional()?;
    let tasks: Vec<String> = list.iter().flat_map(|list| list.lines()).filter(|line| line.trim().starts_with("[ ]") || line.trim().starts_with("[>]")).map(str::to_owned).collect();
    if !tasks.is_empty() {
        return Ok(Some(tasks.join("\n")));
    }
    Ok(reply.and_then(|(_, reply)| open_text(&reply)))
}

/// What a chat asked and answered last, and changed, in small letters.
fn spoken(store: &Store, session: &str, changed: &HashMap<String, i64>) -> Result<String> {
    let mut all: Vec<String> = changed.keys().cloned().collect();
    for kind in ["prompt", "reply"] {
        all.extend(last(store, session, kind)?.map(|(_, text)| text));
    }
    Ok(format!("{}\n", all.join("\n")).to_lowercase())
}

/// Whether `later`, in small letters, speaks of half of what `text` names: then it was done, or is told there.
pub fn is_told(later: &str, text: &str) -> bool {
    const COMMON: [&str; 24] = [
        "still", "open", "left", "then", "with", "this", "that", "from", "have", "need", "needs", "next", "step", "steps", "done", "remaining", "pending",
        "unfinished", "points", "after", "queda", "falta", "pendiente", "para",
    ];
    let later: HashSet<&str> = later.split(|c: char| !c.is_alphanumeric()).collect();
    let text = text.to_lowercase();
    let names: HashSet<&str> =
        text.split(|c: char| !c.is_alphanumeric()).filter(|word| word.chars().count() > 3 && !COMMON.contains(word)).collect();
    names.is_empty() || names.iter().filter(|name| later.contains(*name)).count() * 2 >= names.len()
}

/// What a reply says is not finished: the part under such a heading, or else the sentences that say it.
pub fn open_text(reply: &str) -> Option<String> {
    const OPEN: [&str; 15] = [
        "still to do", "left to do", "still open", "still missing", "still need", "remains to", "remaining:", "not done yet", "not started", "next step",
        "unfinished", "queda por", "quedan por", "falta por", "pendiente",
    ];
    const NOTHING: [&str; 5] = ["nothing", "none", "nada", "no open", "ningun"];
    let text = digest::visible(reply);
    let open = match open_part(&text) {
        Some(at) => text[at..].to_owned(),
        None => {
            let says = |sentence: &&str| OPEN.iter().any(|words| sentence.to_lowercase().contains(words));
            text.lines().flat_map(|line| line.split_inclusive(". ")).filter(says).collect::<Vec<_>>().join(" ")
        }
    };
    let start: String = open.chars().take(80).collect::<String>().to_lowercase();
    (!open.trim().is_empty() && !NOTHING.iter().any(|word| start.contains(word))).then_some(open)
}

/// Where a heading, or a short line that ends in a colon, begins what is unfinished.
pub fn open_part(text: &str) -> Option<usize> {
    const OPEN: [&str; 16] = [
        "still open", "open point", "open question", "left to do", "what is left", "what's left", "remaining", "not done", "pending", "next step",
        "to do", "unfinished", "pendiente", "queda", "falta", "siguiente",
    ];
    let mut from = 0;
    let mut found = None;
    for line in text.split_inclusive('\n') {
        let start = from;
        from += line.len();
        let line = line.trim();
        let is_heading = line.starts_with(['#', '*']) || line.trim_end_matches('*').ends_with(':');
        let line = line.to_lowercase();
        if is_heading && line.chars().count() <= 80 && OPEN.iter().any(|words| line.contains(words)) {
            found = Some(start);
        }
    }
    found
}
