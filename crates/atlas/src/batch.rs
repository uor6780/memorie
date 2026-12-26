//! Saves what agents learned: every valid item, with a fix for each of the others.

use crate::{ApplyReport, MAX_PURPOSE, MAX_WHY, Problem, project::Project};
use anyhow::{Result, anyhow, bail, ensure};
use rusqlite::params;
use serde_json::Value;
use std::path::Path;
use store::{FlowStep, NewFlow, NewNote, NewPurpose, NewRelation, Store};

const MAX_ITEMS: usize = 1000;
const MAX_NOTE: usize = 2000;
const MAX_NAME: usize = 80;
const MAX_STEPS: usize = 30;
const LISTS: [&str; 6] = ["folders", "files", "links", "flows", "notes", "fixed"];
const KEYS: &str = "about, folders, files, links, flows, notes or fixed";

/// Saves a batch written by an agent. Redacts secrets before saving.
pub fn apply(store: &Store, author: &str, batch: &Value) -> Result<ApplyReport> {
    let batch = batch.get("batch").unwrap_or(batch);
    let Some(fields) = batch.as_object() else {
        bail!("the batch must be a JSON object with {KEYS}");
    };
    let author = clean_author(author);
    let project = refreshed(store, batch)?;
    let mut report = ApplyReport::default();
    store.atomic(|| {
        let mut count = |item: String, result: Result<bool>| match result {
            Ok(true) => report.saved += 1,
            Ok(false) => report.unchanged += 1,
            Err(error) => report.problems.push(Problem { item, fix: error.to_string() }),
        };
        // `project` is its earlier name.
        for key in ["project", "about"] {
            if let Some(value) = batch.get(key).filter(|value| !value.is_null()) {
                count(key.into(), about(store, value.get("purpose").unwrap_or(value), &author));
            }
        }
        let mut closed = Vec::new();
        let mut left = MAX_ITEMS;
        for list in LISTS {
            let Some(value) = batch.get(list).filter(|value| !value.is_null()) else { continue };
            let Some(items) = value.as_array() else {
                count(list.into(), Err(anyhow!("must be a list")));
                continue;
            };
            for (index, item) in items.iter().take(left).enumerate() {
                let result = match list {
                    "folders" => describe(store, &project, "folder", item, &author),
                    "files" => describe(store, &project, "file", item, &author),
                    "links" => link(store, &project, item, &author),
                    "flows" => flow(store, &project, item, &author),
                    "fixed" => close(store, item, &mut closed),
                    _ => note(store, &project, item, &author),
                };
                count(format!("{list}[{index}]"), result);
            }
            if items.len() > left {
                count(list.into(), Err(anyhow!("only {MAX_ITEMS} items fit in a batch; send the rest in another")));
            }
            left = left.saturating_sub(items.len());
        }
        for key in fields.keys().filter(|key| !["project", "about", "author"].contains(&key.as_str()) && !LISTS.contains(&key.as_str())) {
            count(
                digest::clean(key).chars().take(40).collect(),
                Err(anyhow!("unknown key; use {KEYS}")),
            );
        }
        report.closed = closed;
        Ok(())
    })?;
    Ok(report)
}

/// Files named in the batch may be newer than the index.
fn refreshed(store: &Store, batch: &Value) -> Result<Project> {
    let project = Project::load(store)?;
    let mut named = Vec::new();
    collect_paths(batch, &mut named);
    let mut missing: Vec<String> = named
        .into_iter()
        .filter_map(|path| store.rel_path(Path::new(path)))
        .filter(|path| project.spelling(path).is_none() && store.root.join(path).is_file())
        .collect();
    missing.sort();
    missing.dedup();
    missing.truncate(MAX_ITEMS);
    if missing.is_empty() {
        return Ok(project);
    }
    for path in &missing {
        index::sync_file(store, Path::new(path))?;
    }
    Project::load(store)
}

fn collect_paths<'a>(value: &'a Value, found: &mut Vec<&'a str>) {
    match value {
        Value::Array(items) => items.iter().for_each(|item| match item {
            Value::String(path) => found.push(path),
            item => collect_paths(item, found),
        }),
        Value::Object(fields) => fields.iter().for_each(|(key, value)| match value {
            Value::String(path) if matches!(key.as_str(), "path" | "from" | "to") => found.push(path),
            Value::String(_) => {}
            value => collect_paths(value, found),
        }),
        _ => {}
    }
}

fn describe(store: &Store, project: &Project, kind: &str, item: &Value, author: &str) -> Result<bool> {
    let path = known_path(store, project, required(item, "path")?)?;
    let is_folder = project.folders.contains_key(&path);
    ensure!(
        is_folder == (kind == "folder"),
        "'{path}' is a {}; put it in {}",
        if is_folder { "folder" } else { "file" },
        if is_folder { "folders" } else { "files" }
    );
    save_purpose(store, format!("{kind}:{path}"), &item["purpose"], &item["keywords"], author)
}

/// The description of the project itself. The word `project` is a path everywhere else, so one may come here.
fn about(store: &Store, purpose: &Value, author: &str) -> Result<bool> {
    if let Some(text) = purpose.as_str() {
        ensure!(
            !is_path(text) && !store.root.join(text.trim()).is_dir(),
            "a path or an empty text does not describe the project; say in one sentence what it does"
        );
    }
    save_purpose(store, "project".into(), purpose, &Value::Null, author)
}

/// Whether a text is written as the place of a folder. A sentence may hold paths, but does not start as one.
pub fn is_path(text: &str) -> bool {
    let text = text.trim();
    let is_drive = matches!(text.as_bytes(), [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic());
    let is_one_word = !text.contains(char::is_whitespace);
    is_drive
        || matches!(text, "." | ".." | "~")
        || ["/", "~/", "./", "../", "\\\\", "file://"].iter().any(|start| text.starts_with(start))
        || is_one_word && text.contains(['/', '\\'])
}

fn close(store: &Store, item: &Value, closed: &mut Vec<i64>) -> Result<bool> {
    let id = item
        .as_i64()
        .or_else(|| item.as_str()?.trim().trim_start_matches("error:").parse().ok())
        .ok_or_else(|| anyhow!("not an error; use an id of the open errors, like error:12"))?;
    if store.close_error(id)? {
        closed.push(id);
        return Ok(true);
    }
    ensure!(store.errors(None)?.iter().any(|error| error.id == id), "there is no error:{id}");
    Ok(false)
}

fn save_purpose(store: &Store, subject: String, purpose: &Value, keywords: &Value, author: &str) -> Result<bool> {
    let purpose = purpose.as_str().ok_or_else(|| anyhow!("'purpose' is missing; say in one sentence what it is for"))?;
    let new = NewPurpose { subject, purpose: short(purpose, "purpose", MAX_PURPOSE)?, keywords: words(keywords)?, author: author.to_owned() };
    let changed = store.set_purpose(&new)?;
    make_searchable(store, &new.subject, &new.purpose, &new.keywords)?;
    Ok(changed)
}

/// The chunk with the purpose is the only one of its file without a line.
fn make_searchable(store: &Store, subject: &str, purpose: &str, keywords: &[String]) -> Result<()> {
    let Some((_, path)) = subject.split_once(':') else { return Ok(()) };
    let body = [purpose, &keywords.join(", ")].join("\n");
    let body = body.trim_end();
    let old: Vec<(i64, String)> = store
        .conn
        .prepare_cached("SELECT id, body FROM chunks WHERE kind = 'file' AND ref = ?1 AND line_start IS NULL")?
        .query_map([path], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    if old.len() == 1 && old[0].1 == body {
        return Ok(());
    }
    for (id, _) in old {
        store.conn.execute("DELETE FROM chunks_fts WHERE rowid = ?1", params![id])?;
        store.conn.execute("DELETE FROM chunks WHERE id = ?1", params![id])?;
    }
    store.index_chunk("file", path, Some(path), purpose, None, body)?;
    Ok(())
}

/// Indexing a file again drops its purpose from search; this puts back the missing ones.
pub fn restore_search(store: &Store) -> Result<()> {
    let missing: Vec<(String, String, String)> = store
        .conn
        .prepare_cached(
            "SELECT p.subject, p.purpose, p.keywords FROM purposes p
             WHERE p.subject != 'project' AND NOT EXISTS (
               SELECT 1 FROM chunks c WHERE c.kind = 'file' AND c.line_start IS NULL
                 AND c.ref = substr(p.subject, instr(p.subject, ':') + 1))",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    if missing.is_empty() {
        return Ok(());
    }
    store.atomic(|| {
        missing.iter().try_for_each(|(subject, purpose, keywords)| {
            make_searchable(store, subject, purpose, std::slice::from_ref(keywords))
        })
    })
}

fn link(store: &Store, project: &Project, item: &Value, author: &str) -> Result<bool> {
    store.set_relation(&NewRelation {
        src: known_path(store, project, required(item, "from")?)?,
        dst: known_path(store, project, required(item, "to")?)?,
        kind: required(item, "kind")?.trim().to_lowercase(),
        why: short(required(item, "why")?, "why", MAX_WHY)?,
        author: author.to_owned(),
    })
}

fn flow(store: &Store, project: &Project, item: &Value, author: &str) -> Result<bool> {
    let steps = item["steps"].as_array().ok_or_else(|| anyhow!("'steps' must be a list of {{path, does}}"))?;
    ensure!(steps.len() <= MAX_STEPS, "{} steps; keep the {MAX_STEPS} that matter", steps.len());
    let steps = steps
        .iter()
        .map(|step| {
            Ok(FlowStep {
                path: known_path(store, project, required(step, "path")?)?,
                does: short(required(step, "does")?, "does", MAX_PURPOSE)?,
            })
        })
        .collect::<Result<_>>()?;
    store.set_flow(&NewFlow {
        name: text(required(item, "name")?, "name", MAX_NAME)?,
        steps,
        why: optional(item, "why", usize::MAX)?.map(|why| short(&why, "why", MAX_WHY)).transpose()?,
        author: author.to_owned(),
    })
}

fn note(store: &Store, project: &Project, item: &Value, author: &str) -> Result<bool> {
    let files = match &item["files"] {
        Value::Null => Vec::new(),
        Value::Array(files) => files
            .iter()
            .map(|file| known_path(store, project, file.as_str().ok_or_else(|| anyhow!("'files' must be a list of paths"))?))
            .collect::<Result<_>>()?,
        _ => bail!("'files' must be a list of paths"),
    };
    let note = NewNote {
        kind: required(item, "kind")?.to_owned(),
        text: text(required(item, "text")?, "text", MAX_NOTE)?,
        why: optional(item, "why", MAX_NOTE)?,
        keywords: words(&item["keywords"])?,
        evidence: optional(item, "evidence", MAX_NOTE)?,
        author: author.to_owned(),
        session: None,
        files,
    };
    let known = store
        .conn
        .prepare_cached("SELECT 1 FROM notes WHERE status = 'current' AND kind = ?1 AND text = ?2")?
        .exists(params![note.kind, note.text])?;
    let id = store.add_note(&note)?;
    if let Some(old) = replaced(&note.text).filter(|old| *old != id) {
        store.note_set_status(old, "superseded")?;
    }
    Ok(!known)
}

/// The id in a note that starts with 'Replaces note:12'.
fn replaced(text: &str) -> Option<i64> {
    let rest = text.strip_prefix("Replaces note:")?;
    rest.split(|letter: char| !letter.is_ascii_digit()).next()?.parse().ok()
}

fn known_path(store: &Store, project: &Project, written: &str) -> Result<String> {
    let written = written.trim();
    let shown: String = digest::clean(written).chars().take(120).collect();
    let path = store.rel_path(Path::new(written)).ok_or_else(|| {
        anyhow!("'{shown}' is not inside the project; use a path relative to the root")
    })?;
    if let Some(path) = project.spelling(&path) {
        return Ok(path);
    }
    let closest = project.closest(&path);
    if store.root.join(&path).exists() {
        bail!("'{shown}' exists but Memorie does not index it (ignored, empty folder, binary or too large); leave it out");
    }
    match closest.is_empty() {
        true => bail!("'{shown}' does not exist"),
        false => bail!("'{shown}' does not exist; closest: {}", closest.join(", ")),
    }
}

fn required<'a>(item: &'a Value, key: &str) -> Result<&'a str> {
    item[key].as_str().ok_or_else(|| anyhow!("'{key}' is missing or not text"))
}

fn optional(item: &Value, key: &str, max: usize) -> Result<Option<String>> {
    match &item[key] {
        Value::Null => Ok(None),
        Value::String(value) if value.trim().is_empty() => Ok(None),
        Value::String(value) => text(value, key, max).map(Some),
        _ => bail!("'{key}' must be text"),
    }
}

fn text(value: &str, key: &str, max: usize) -> Result<String> {
    let value = one_line(&digest::clean(value));
    ensure!(!value.is_empty(), "'{key}' is empty");
    let length = value.chars().count();
    ensure!(length <= max, "'{key}' is {} characters too long (max {max})", length - max);
    Ok(value)
}

/// A description is cut to its size: sending it back would cost the agent another call for a few words.
fn short(value: &str, key: &str, max: usize) -> Result<String> {
    Ok(cut(text(value, key, usize::MAX)?, max))
}

/// Up to the end of a sentence when that keeps at least half, otherwise of a word.
fn cut(text: String, max: usize) -> String {
    let Some((end, _)) = text.char_indices().nth(max) else { return text };
    let mut sentence = text[..end].char_indices().filter(|(at, letter)| {
        let mut after = text[at + letter.len_utf8()..].chars();
        ".!?;".contains(*letter) && after.next() == Some(' ') && (*letter == ';' || after.next().is_some_and(char::is_uppercase))
    });
    if let Some((at, letter)) = sentence.next_back().filter(|(at, _)| at * 2 >= end) {
        let kept = &text[..at + letter.len_utf8()];
        return kept.trim_end_matches(';').to_owned();
    }
    // One place is for the mark that something is missing.
    let room = text.char_indices().nth(max - 1).map_or(end, |(at, _)| at);
    let word = if text[room..].starts_with(' ') { room } else { text[..room].rfind(' ').filter(|at| at * 2 >= room).unwrap_or(room) };
    format!("{}…", text[..word].trim_end_matches([' ', ',', ':', ';', '-', '(']))
}

pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn words(value: &Value) -> Result<Vec<String>> {
    let list: Vec<&str> = match value {
        Value::Null => return Ok(Vec::new()),
        Value::String(list) => list.split(',').collect(),
        Value::Array(list) => list.iter().filter_map(Value::as_str).flat_map(|word| word.split(',')).collect(),
        _ => bail!("'keywords' must be a list of words"),
    };
    Ok(list
        .into_iter()
        .map(|word| one_line(&digest::clean(word)).chars().take(40).collect::<String>())
        .filter(|word| !word.is_empty())
        .take(12)
        .collect())
}

fn clean_author(author: &str) -> String {
    let author: String = author
        .trim()
        .to_lowercase()
        .chars()
        .filter(|letter| letter.is_alphanumeric() || "-_. ".contains(*letter))
        .take(40)
        .collect();
    if matches!(author.trim(), "" | store::AUTOMATIC) { "agent".into() } else { author.trim().into() }
}

#[cfg(test)]
mod tests {
    use super::{cut, is_path};

    #[test]
    fn a_long_description_ends_at_a_sentence_or_a_word() {
        let cut = |text: &str, max| cut(text.to_owned(), max);
        assert_eq!(cut("Sells tickets.", 14), "Sells tickets.");
        assert_eq!(cut("Sells tickets. Sends them by mail to the person.", 20), "Sells tickets.");
        assert_eq!(cut("Sells tickets, e.g. for trains and boats", 24), "Sells tickets, e.g. for…");
        assert_eq!(cut("Hi. Sells tickets for trains", 20), "Hi. Sells tickets…");
        assert_eq!(cut("Añade señales, número a número", 15), "Añade señales…");
        assert_eq!(cut(&"ñ".repeat(30), 10), format!("{}…", "ñ".repeat(9)));
        for max in 2..40 {
            assert!(cut("Añade el año; the rest (as is) follows. Then more", max).chars().count() <= max);
        }
    }

    #[test]
    fn paths_and_descriptions_are_told_apart() {
        for path in ["/work/my shop", "~/shop", "./shop", "..", "C:\\work\\shop", "file:///work", "work/shop", " /work "] {
            assert!(is_path(path), "{path}");
        }
        for text in ["Sells tickets", "Shop", "Serves /tickets and /users", "Client/server chat for teams", "Tool: sells tickets", "Copies files from ~/in to /srv/out each night"] {
            assert!(!is_path(text), "{text}");
        }
    }
}
