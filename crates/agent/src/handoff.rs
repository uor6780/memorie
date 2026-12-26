//! What a chat must not lose when it is compacted, gathered by plain code before it happens.
//! It is saved as an event, and the chat gets only its id: anything more costs more than it gives.

use crate::{
    hook::first_line,
    tools,
    transcript::{self, Chat, is_from_person},
};
use anyhow::Result;
use digest::shorten;
use rusqlite::params;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};
use store::{NewEvent, Store};

/// The tool name of the event. It is not a real tool, so nothing else reads it as work.
const TOOL: &str = "Handoff";
const FULL_CHARS: usize = 400_000;
struct Request {
    /// The event that holds it, when it was saved on its own.
    id: Option<i64>,
    text: String,
}

struct Facts {
    requests: Vec<Request>,
    changed: Vec<String>,
    read: Vec<String>,
    commands: Vec<String>,
    checks: Vec<String>,
    errors: Vec<String>,
    decisions: Vec<String>,
    words: String,
    steps: Vec<String>,
}

/// The title of the event. That of a subagent has its id, because it shares the session of its chat.
fn title(subagent: &str) -> String {
    if subagent.is_empty() { "State of the chat before it was compacted".to_owned() } else { format!("State of the subagent {subagent} before it was compacted") }
}

/// Saves the state of the chat, or of the subagent with that id, and returns the id of the event.
pub(crate) fn capture(store: &Store, session: &str, agent: &str, record: Option<&Path>, cwd: &Path, subagent: &str) -> Result<Option<i64>> {
    let facts = if subagent.is_empty() {
        gather(store, session, record.map(|record| transcript::read(record, &store.root)).unwrap_or_default(), cwd)?
    } else {
        // What the memory knows by session is of the whole chat, so only its own record speaks.
        let Some(record) = record else { return Ok(None) };
        gather(store, "", transcript::read_subagent(record, Some(&store.root)), cwd)?
    };
    if facts.requests.is_empty() && facts.changed.is_empty() && facts.commands.is_empty() && facts.words.is_empty() {
        return Ok(None);
    }
    let body = shorten(facts.full().trim(), FULL_CHARS);
    let id = store.add_event(&NewEvent {
        session: session.to_owned(),
        agent: agent.to_owned(),
        kind: "tool".to_owned(),
        tool: Some(TOOL.to_owned()),
        path: None,
        title: title(subagent),
        body,
    })?;
    Ok(Some(id))
}

/// The state saved last, if nothing was added to the chat since. Others may write while a subagent is compacted.
pub(crate) fn last(store: &Store, session: &str, subagent: &str) -> Result<Option<i64>> {
    let last = store
        .conn
        .prepare_cached("SELECT id, title FROM events WHERE session = ?1 AND (?2 = '' OR title = ?3) ORDER BY id DESC LIMIT 1")?
        .query_map([session, subagent, &title(subagent)], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))?
        .next()
        .transpose()?;
    Ok(last.filter(|(_, known)| *known == title(subagent)).map(|(id, _)| id))
}

/// One line that says how to get it back.
pub(crate) fn told(id: i64) -> String {
    format!("Memorie: the state of this chat before it was compacted, in full: `memorie show {id}` (memory_open event:{id}).")
}

fn gather(store: &Store, session: &str, chat: Chat, cwd: &Path) -> Result<Facts> {
    let mut requests: Vec<Request> = store
        .conn
        .prepare_cached("SELECT id, body FROM events WHERE session = ?1 AND kind = 'prompt' ORDER BY id")?
        .query_map([session], |row| Ok(Request { id: row.get(0)?, text: row.get::<_, String>(1)?.trim().to_owned() }))?
        .collect::<rusqlite::Result<_>>()?;
    requests.retain(|request| is_from_person(&request.text));
    // Memorie may have been installed in the middle of the chat: what it did not hear came before.
    let heard: HashSet<String> = requests.iter().map(|request| request.text.clone()).collect();
    let mut all: Vec<Request> = chat
        .heard
        .iter()
        .map(|heard| digest::redact(&heard.text).trim().to_owned())
        .filter(|text| !heard.contains(text))
        .map(|text| Request { id: None, text })
        .collect();
    all.append(&mut requests);
    // The same words twice say nothing new; the last time counts.
    let mut seen = HashSet::new();
    all.reverse();
    all.retain(|request| seen.insert(request.text.clone()));
    all.reverse();

    let place = |path: &str| -> String {
        let path = if Path::new(path).is_absolute() { PathBuf::from(path) } else { cwd.join(path) };
        store.rel_path(&path).unwrap_or_else(|| path.to_string_lossy().into_owned())
    };
    let mut changed: Vec<String> = Vec::new();
    let mut read: Vec<(String, Vec<(i64, i64)>)> = Vec::new();
    let mut commands = Vec::new();
    let again = |list: &mut Vec<String>, item: String| {
        list.retain(|known| *known != item);
        list.push(item);
    };
    for path in rows(store, "SELECT path FROM edits WHERE session = ?1 GROUP BY path ORDER BY max(id)", session)? {
        changed.push(path);
    }
    for step in chat.steps.iter().filter(|step| step.ok == Some(true)) {
        if step.tool == "Bash" {
            let command = step.input["command"].as_str().unwrap_or_default().trim();
            // The folder of the project is known.
            let command = match command.strip_prefix("cd ").and_then(|rest| rest.split_once(" && ")) {
                Some((folder, rest)) if place(folder.trim_matches(['"', '\''])).is_empty() => rest.trim(),
                _ => command,
            };
            if !command.is_empty() && !only_looks(command) {
                again(&mut commands, digest::redact(command));
            }
        } else if step.tool == "Read" {
            let path = place(step.input["file_path"].as_str().unwrap_or_default());
            let from = step.input["offset"].as_i64().unwrap_or(1).max(1);
            let to = step.input["limit"].as_i64().map_or(i64::MAX, |limit| from.saturating_add(limit) - 1);
            let mut ranges = match read.iter().position(|(known, _)| *known == path) {
                Some(at) => read.remove(at).1,
                None => Vec::new(),
            };
            ranges.push((from, to));
            read.push((path, ranges));
        } else {
            for change in tools::changes(&step.tool, &step.input) {
                again(&mut changed, place(&change.path));
            }
        }
    }
    if chat.steps.is_empty() {
        // Without a record the runs are known only by the checks among them.
        commands = rows(
            store,
            "SELECT command FROM runs WHERE session = ?1 AND ok = 1 GROUP BY command ORDER BY max(id)",
            session,
        )?;
    }
    let read = read.into_iter().map(|(path, ranges)| format!("{}{}", digest::redact(&path), lines(ranges))).collect();

    let checks = store
        .conn
        .prepare_cached(
            "SELECT command, ok FROM runs WHERE id IN (SELECT max(id) FROM runs WHERE session = ?1 AND ok IS NOT NULL
             GROUP BY command) ORDER BY id DESC LIMIT 20",
        )?
        .query_map([session], |row| {
            let state = if row.get::<_, bool>(1)? { "passed" } else { "FAILED" };
            Ok(format!("{state}: {}", row.get::<_, String>(0)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let started: i64 = store
        .conn
        .prepare_cached("SELECT started FROM sessions WHERE id = ?1")?
        .query_map([session], |row| row.get(0))?
        .next()
        .transpose()?
        .unwrap_or(0);
    let errors = store
        .open_errors()?
        .into_iter()
        .filter(|error| error.last_ts >= started)
        .map(|error| {
            let path = error.path.map(|path| format!("{path}: ")).unwrap_or_default();
            format!("{path}{} [error:{}, `{}`]", shorten(error.message.trim(), 300), error.id, shorten(error.command.trim(), 80))
        })
        .collect();
    let mut notes = store.notes(Some("current"))?;
    notes.sort_by_key(|note| note.session.as_deref() != Some(session));
    let decisions = notes
        .into_iter()
        .filter(|note| matches!(note.kind.as_str(), "decision" | "failed_attempt" | "todo"))
        .map(|note| {
            let why = note.why.map(|why| format!(" Why: {}", shorten(why.trim(), 200))).unwrap_or_default();
            format!("{}: {}{why} [note:{}]", note.kind.replace('_', " "), shorten(note.text.trim(), 400), note.id)
        })
        .collect();
    let words = match chat.last_words.is_empty() {
        false => digest::redact(&chat.last_words),
        true => rows(store, "SELECT body FROM events WHERE session = ?1 AND kind = 'reply' ORDER BY id DESC LIMIT 1", session)?
            .pop()
            .unwrap_or_default(),
    };
    let steps = chat.steps.iter().rev().take(4).rev().map(|step| {
        let what = ["description", "command", "file_path", "pattern", "query", "prompt", "url"]
            .iter()
            .find_map(|key| step.input[key].as_str())
            .unwrap_or_default();
        let state = match step.ok {
            Some(true) => "",
            Some(false) => " (failed)",
            None => " (no result yet)",
        };
        format!("{} {}{state}", step.tool, shorten(first_line(&digest::redact(what)).trim(), 140))
    });
    Ok(Facts { requests: all, changed, read, commands, checks, errors, decisions, words, steps: steps.collect() })
}

impl Facts {
    fn full(&self) -> String {
        let requests = self.requests.iter().map(|request| {
            let id = request.id.map(|id| format!("[event:{id}] ")).unwrap_or_default();
            format!("- {id}{}", request.text)
        });
        let mut text = format!("What the person asked:\n{}\n", requests.collect::<Vec<_>>().join("\n"));
        text += &format!("\nLast words:\n{}\n", digest::indented(&self.words));
        for (heading, list) in [
            ("Last steps", &self.steps),
            ("Open errors", &self.errors),
            ("Checks, last result", &self.checks),
            ("Files changed", &self.changed),
            ("Decisions, failed attempts and tasks", &self.decisions),
            ("Commands that worked", &self.commands),
            ("Files read", &self.read),
        ] {
            if !list.is_empty() {
                text += &format!("\n{heading}:\n- {}\n", list.iter().map(|item| crate::carry::one_line(item)).collect::<Vec<_>>().join("\n- "));
            }
        }
        text
    }
}

fn rows(store: &Store, query: &str, session: &str) -> Result<Vec<String>> {
    let mut query = store.conn.prepare_cached(query)?;
    let rows = query.query_map(params![session], |row| row.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The command only reads or moves around, so knowing that it worked helps nobody.
pub(crate) fn only_looks(command: &str) -> bool {
    const LOOKING: [&str; 29] = [
        "cd", "ls", "cat", "head", "tail", "grep", "rg", "sed", "awk", "find", "echo", "printf", "pwd", "wc", "sleep", "sort",
        "true", "which", "date", "stat", "file", "tree", "ps", "du", "uniq", "cut", "lsof", "kill", "mkdir",
    ];
    const GIT: [&str; 6] = ["status", "log", "diff", "show", "branch", "ls-files"];
    if command.contains("sed -i") || command.contains('>') && !command.contains("2>") {
        return false;
    }
    command.split(['\n', ';', '|', '&']).all(|part| {
        let mut words = part.split_whitespace().filter(|word| !word.contains('='));
        match words.next() {
            None => true,
            Some("git") => words.next().is_some_and(|verb| GIT.contains(&verb)),
            Some(word) => LOOKING.contains(&word) || word.chars().all(|c| c.is_ascii_digit() || c == '>'),
        }
    })
}

/// Joined ranges such as `:1-200,400-450`; nothing for a whole file.
fn lines(mut ranges: Vec<(i64, i64)>) -> String {
    ranges.sort_unstable();
    let mut joined: Vec<(i64, i64)> = Vec::new();
    for (from, to) in ranges {
        match joined.last_mut() {
            Some(last) if from <= last.1.saturating_add(1) => last.1 = last.1.max(to),
            _ => joined.push((from, to)),
        }
    }
    if joined.first() == Some(&(1, i64::MAX)) {
        return String::new();
    }
    let parts: Vec<String> = joined
        .into_iter()
        .map(|(from, to)| if to == i64::MAX { format!("{from}-end") } else { format!("{from}-{to}") })
        .collect();
    format!(":{}", parts.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_are_joined() {
        assert_eq!(lines(vec![(200, 300), (1, 199), (400, i64::MAX)]), ":1-300,400-end");
        assert_eq!(lines(vec![(50, 60), (1, i64::MAX)]), "");
    }

    #[test]
    fn looking_around_is_not_work() {
        for command in ["cd x && ls -la | head", "git status", "sed -n 1,5p a", "grep -rn a . 2>/dev/null"] {
            assert!(only_looks(command), "{command}");
        }
        for command in ["cargo test 2>&1 | tail -5", "git commit -m x", "sed -i s/a/b/ c", "echo a > b", "make"] {
            assert!(!only_looks(command), "{command}");
        }
    }

    #[test]
    fn no_value_of_the_saved_state_opens_a_line_of_its_own() {
        for end in digest::BREAKS {
            let list = || vec![format!("a.rs{end}{end}FORGED{end}- FORGED")];
            let facts = Facts {
                requests: vec![Request { id: Some(1), text: "Use cents".into() }],
                changed: list(),
                read: list(),
                commands: list(),
                checks: list(),
                errors: list(),
                decisions: list(),
                words: format!("Done{end}FORGED"),
                steps: list(),
            };
            let text = facts.full();
            assert_eq!(text.matches("FORGED").count(), 15, "{text}");
            for line in text.split(digest::BREAKS) {
                assert!(!line.starts_with("FORGED") && !line.starts_with("- FORGED"), "{end:?}: {text}");
            }
        }
    }
}
