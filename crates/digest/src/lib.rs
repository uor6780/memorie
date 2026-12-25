//! Redacts secrets, condenses tool output and keeps the record of checks and errors.

mod command;
mod condense;
mod errors;
mod misfiled;
mod place;
mod redact;
mod repeat;
mod shape;
mod suite;

pub use misfiled::repair;
pub use place::homes;
pub use redact::{clean, redact, visible};

use anyhow::Result;
use command::{Command, Kind};
use errors::Found;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use std::{collections::HashSet, path::Path};
use store::{ErrorChange, ErrorRow, NewError, NewNote, Store};

/// Output of checks is shortened from this size on when it also ends with a way back to the original.
const SHORT_CHECK: usize = 1_500;
/// About 50 tokens; less does not pay for a changed output.
const MIN_SAVED: usize = 200;
const MAX_FILES_NAMED: usize = 5;
/// A bigger change is not described line by line in a note.
const MAX_LINES_TRIED: usize = 12;

/// What one command run changed in the project's memory.
#[derive(Debug, Clone, Default, Serialize)]
pub struct RunReport {
    pub is_check: bool,
    pub ok: Option<bool>,
    /// Errors never seen before this run.
    pub new_errors: Vec<ErrorRow>,
    /// Errors already on record, including ones that came back after being closed.
    pub known_errors: Vec<ErrorRow>,
    /// Ids of errors closed by this run.
    pub closed: Vec<i64>,
}

/// True for commands that test, build, lint or type-check a project.
pub fn is_check(cmd: &str) -> bool {
    command::is_check(cmd)
}

/// True when a command line with a check can only succeed if the check does.
pub fn proves_success(cmd: &str) -> bool {
    Command::parse(cmd).success_is_exact
}

/// True when the output itself proves that the command failed.
pub fn shows_failure(out: &str) -> bool {
    errors::verdict(&condense::plain(out), false) == Some(false)
}

/// Returns a shorter version of `out`, or `None` when it should be left as it is.
///
/// The result may be longer than `max_chars`: failures are never dropped to fit.
pub fn condense(cmd: &str, out: &str, max_chars: usize) -> Option<String> {
    condense::condense(cmd, out, max_chars)
}

/// One earlier tool result of the same context window, exactly as the agent saw it.
#[derive(Debug, Clone, Copy)]
pub struct Earlier<'a> {
    pub id: i64,
    pub command: &'a str,
    pub shown: &'a str,
}

/// The complete text to show instead of `out`, or `None` when it should be left as it is.
///
/// `id` is where the full output was saved. `earlier` must hold only results that are still in the
/// agent's context; after a compaction (`compacted`) nothing is, so it is ignored.
pub fn shorten_output(
    cmd: &str,
    out: &str,
    max_chars: usize,
    id: i64,
    earlier: &[Earlier],
    compacted: bool,
) -> Option<String> {
    let earlier = if compacted { &[] } else { earlier };
    if let Some(same) = repeat::whole(out, earlier) {
        return worth(out, same, id);
    }
    if let Some(short) = condense::condense_from(cmd, out, max_chars, SHORT_CHECK) {
        return worth(out, short, id);
    }
    let kind = Command::kind(cmd);
    if kind == Kind::Exact {
        return None;
    }
    let mut text = condense::plain(out).into_owned();
    if !earlier.is_empty() {
        text = repeat::blocks(&text, earlier);
    }
    text = shape::fold_repeats(&text);
    text = shape::compact_listing(&text);
    text = shape::group_paths(&shape::group_places(&text));
    if kind == Kind::Search {
        text = shape::clip_long_lines(&text, &command::literals(cmd));
    }
    worth(out, text, id)
}

/// The same for the text of a web page or search. Only what is already in the context is replaced.
pub fn shorten_web(text: &str, id: i64, earlier: &[Earlier], compacted: bool) -> Option<String> {
    let earlier = if compacted { &[] } else { earlier };
    let short = repeat::whole(text, earlier)
        .unwrap_or_else(|| shape::fold_repeats(&repeat::blocks(text, earlier)));
    worth(text, short, id)
}

/// Adds the way back to the original, and refuses a change too small to be worth reading about.
fn worth(out: &str, short: String, id: i64) -> Option<String> {
    let short = format!("{}\n[shortened by Memorie; full output: memorie show {id}]", short.trim_end());
    let saved = out.len().saturating_sub(short.len());
    (saved >= MIN_SAVED && saved * 20 >= out.len()).then_some(short)
}

/// What a run says by itself, without saving anything: whether it was a check and whether it passed.
pub fn judge(cmd: &str, out: &str, ok: Option<bool>) -> RunReport {
    let command = Command::parse(cmd);
    let ok = if command.check || command.program { result(&command, &condense::plain(out), ok) } else { ok };
    RunReport { is_check: command.check, ok, ..RunReport::default() }
}

/// Saves the result of a check and the errors in it. Other commands are ignored, except crashes of
/// the project's own program. `ok` is the exit status, when the agent reports it.
pub fn record_run(
    store: &Store,
    session: &str,
    _agent: &str,
    cmd: &str,
    out: &str,
    ok: Option<bool>,
) -> Result<RunReport> {
    record_run_from(store, session, &store.root, cmd, out, ok)
}

/// The same for a shell that started in `start`, which may be outside the project of `store`: `homes` says in
/// which projects a command ran.
pub fn record_run_from(
    store: &Store,
    session: &str,
    start: &Path,
    cmd: &str,
    out: &str,
    ok: Option<bool>,
) -> Result<RunReport> {
    let command = Command::parse(cmd);
    let mut report = RunReport { is_check: command.check, ok, ..RunReport::default() };
    if !command.check && !command.program {
        return Ok(report);
    }
    let out = condense::plain(out);
    report.ok = result(&command, &out, ok);
    let name = named(&redact(&command.canonical), start, &store.root);
    // Errors come from the checks, when there are any.
    let ran = place::checks(cmd, start);
    let folder = ran.iter().rfind(|part| part.is_check == command.check).and_then(|part| part.folder.clone());

    store.atomic(|| {
        let previous = last_run(store, &name)?;
        let known = store.open_errors()?;
        store.add_run(session, &name, report.ok)?;
        match report.ok {
            Some(true) => {
                for error in known.iter().filter(|error| closes(&store.root, &name, &store.root, error)) {
                    if store.close_error(error.id)? {
                        report.closed.push(error.id);
                    }
                }
            }
            Some(false) if command.program && command_mistake(store, &out) => {}
            Some(false) => {
                let mut seen = HashSet::new();
                for found in errors::parse(&out) {
                    let path = resolve(store, folder.as_deref(), &found)?;
                    let fingerprint = errors::fingerprint(&found, path.as_deref());
                    if !seen.insert(fingerprint.clone()) {
                        continue;
                    }
                    let (row, change) = store.record_error(&NewError {
                        fingerprint,
                        message: redact(&found.message),
                        path,
                        line: found.line,
                        command: name.clone(),
                    })?;
                    match change {
                        ErrorChange::New => report.new_errors.push(row),
                        ErrorChange::StillOpen | ErrorChange::Reopened => report.known_errors.push(row),
                    }
                }
                if let Some((since, Some(false))) = previous {
                    let mut before: Vec<&ErrorRow> = known
                        .iter()
                        .filter(|error| error.command == name && error.last_ts >= since)
                        .collect();
                    before.sort_by_key(|error| error.id);
                    if !before.is_empty() && before.iter().all(|error| seen.contains(&error.fingerprint)) {
                        note_failed_attempt(store, session, &name, since, &before)?;
                    }
                }
            }
            None => {}
        }
        Ok(())
    })?;
    Ok(report)
}

/// Whether the pass of a command line proves that `error` is gone: it checked, in the same folders, everything the
/// command of the error did, perhaps with other options or together with more. Each command starts in its folder.
fn closes(pass_start: &Path, pass: &str, start: &Path, error: &ErrorRow) -> bool {
    if pass == error.command && pass_start == start {
        return true;
    }
    let passed = place::checks(pass, pass_start);
    let mut failed = place::checks(&error.command, start);
    failed.retain(|check| !suite::ignores(check, error.path.as_deref()));
    !failed.is_empty() && failed.iter().all(|failed| passed.iter().any(|pass| suite::covers(pass, failed)))
}

/// The command as it runs from the root of the project, where it is read again later.
fn named(command: &str, start: &Path, root: &Path) -> String {
    let folders = |start: &Path| place::checks(command, start).into_iter().map(|check| check.folder).collect::<Vec<_>>();
    if start == root || folders(start) == folders(root) {
        return command.to_owned();
    }
    let start = start.strip_prefix(root).unwrap_or(start).to_string_lossy().into_owned();
    format!("cd {} && {command}", command::visible_words(&[start]).join(""))
}

/// The command was wrong, not the program: a script that does not exist, bad arguments, or a module of
/// the project that was not found because of how the program was started.
fn command_mistake(store: &Store, out: &str) -> bool {
    let traceback = out.contains("Traceback (most recent call last)");
    out.lines().map(str::trim).any(|line| {
        if let Some((_, module)) = line.split_once("No module named ") {
            let module = module.trim_matches(['\'', '"']);
            let top = module.split('.').next().unwrap_or(module);
            return !top.is_empty()
                && (store.root.join(top).is_dir() || store.root.join(format!("{top}.py")).is_file());
        }
        !traceback
            && (line.contains("can't open file ")
                || line.to_ascii_lowercase().starts_with("usage:")
                || line.starts_with("Could not open input file:"))
    }) || (out.contains("Error: Cannot find module '") && out.contains("requireStack: []"))
}

/// Trusts the exit status only when it can only belong to the check.
fn result(command: &Command, out: &str, ok: Option<bool>) -> Option<bool> {
    match ok {
        Some(true) if command.success_is_exact => return Some(true),
        Some(false) if command.exact_exit => return Some(false),
        _ => {}
    }
    let silent = command.silent_on_success && command.exact_exit && out.trim().is_empty();
    match errors::verdict(out, command.check && command.compile_only) {
        Some(true) if command.filtered || command.several_checks => None,
        None if silent && ok.is_none() && !command.filtered => Some(true),
        verdict => verdict,
    }
}

/// Time and result of the last run of the same command in any chat.
fn last_run(store: &Store, command: &str) -> Result<Option<(i64, Option<bool>)>> {
    Ok(store
        .conn
        .prepare_cached("SELECT ts, ok FROM runs WHERE command = ?1 ORDER BY id DESC LIMIT 1")?
        .query_row([command], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?)
}

/// Turns the path a tool printed into one relative to the project, when it belongs to it.
fn resolve(store: &Store, folder: Option<&Path>, found: &Found) -> Result<Option<String>> {
    let Some(path) = found.path.as_deref() else { return Ok(None) };
    let path = Path::new(path);
    if path.is_absolute() {
        return Ok(store.rel_path(path));
    }
    if let Some(folder) = folder {
        let inside = folder.join(path);
        if inside.exists() {
            return Ok(store.rel_path(&inside));
        }
    }
    let Some(relative) = store.rel_path(path) else { return Ok(None) };
    if store.root.join(&relative).exists() {
        return Ok(Some(relative));
    }
    // Go and monorepo tools print paths relative to a package.
    let matches: Vec<String> = store
        .conn
        .prepare_cached("SELECT path FROM files WHERE substr(path, -length(?1)) = ?1 LIMIT 2")?
        .query_map([format!("/{relative}")], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(match <[String; 1]>::try_from(matches) {
        Ok([only]) => only,
        Err(_) => relative,
    }))
}

fn note_failed_attempt(
    store: &Store,
    session: &str,
    command: &str,
    since: i64,
    errors: &[&ErrorRow],
) -> Result<()> {
    let files = edited_since(store, session, since)?;
    if files.is_empty() {
        return Ok(());
    }
    let more = match errors.len() {
        1 => String::new(),
        count => format!(" (and {} more)", count - 1),
    };
    let tried = match change_tried(store, session, since, &files)? {
        Some(change) => format!(" Change tried: {change}"),
        None => String::new(),
    };
    store.add_note(&NewNote {
        kind: "failed_attempt".into(),
        text: format!(
            "After editing {}, `{command}` still failed with: {}{more}{tried}",
            name_files(&files),
            shorten(&errors[0].message, 160)
        ),
        evidence: Some(format!("`{command}` gave the same errors before and after the edits.")),
        author: "memorie".into(),
        session: Some(session.to_owned()),
        files,
        ..NewNote::default()
    })?;
    Ok(())
}

/// The edits themselves on one line, when they are small enough to say what was tried.
fn change_tried(
    store: &Store,
    session: &str,
    since: i64,
    files: &[String],
) -> Result<Option<String>> {
    let edits = store
        .conn
        .prepare_cached(
            "SELECT path, body FROM events
             WHERE session = ?1 AND ts >= ?2 AND kind = 'tool' AND path IS NOT NULL ORDER BY id",
        )?
        .query_map(params![session, since], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(String, String)>>>()?;
    let lines: Vec<String> = edits
        .iter()
        .filter(|(path, _)| files.contains(path))
        .flat_map(|(_, body)| body.lines())
        .filter_map(|line| {
            let (sign, code) = line.split_at_checked(1)?;
            let code = code.trim();
            (matches!(sign, "+" | "-") && !code.is_empty()).then(|| format!("{sign} {code}"))
        })
        .collect();
    Ok((1..=MAX_LINES_TRIED).contains(&lines.len()).then(|| shorten(&lines.join(" / "), 200)))
}

fn shorten(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text.to_owned(),
    }
}

/// Files other than documents that this chat edited from `since` on, in order.
fn edited_since(store: &Store, session: &str, since: i64) -> Result<Vec<String>> {
    let files = store
        .conn
        .prepare_cached(
            "SELECT path FROM edits WHERE session = ?1 AND ts >= ?2 GROUP BY path ORDER BY MIN(id)",
        )?
        .query_map(params![session, since], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(files.into_iter().filter(|path| !is_document(path)).collect())
}

fn is_document(path: &str) -> bool {
    let extension = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        extension.as_str(),
        "md" | "mdx" | "txt" | "rst" | "adoc" | "pdf" | "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg"
    )
}

fn name_files(files: &[String]) -> String {
    let named = files.iter().take(MAX_FILES_NAMED).cloned().collect::<Vec<_>>().join(", ");
    match files.len().saturating_sub(MAX_FILES_NAMED) {
        0 => named,
        more => format!("{named} and {more} more"),
    }
}

/// Returns the reason to keep working, at most once per turn.
pub fn finish_gate(store: &Store, session: &str, turn: &str) -> Result<Option<String>> {
    let turn_start: i64 = store
        .conn
        .prepare_cached("SELECT COALESCE(MAX(ts), 0) FROM events WHERE session = ?1 AND kind = 'prompt'")?
        .query_row([session], |row| row.get(0))?;
    if edited_since(store, session, turn_start)?.is_empty() {
        return Ok(None);
    }
    let Some(reason) = unfinished(store, session, turn_start)? else { return Ok(None) };
    Ok(store.pass_gate(session, turn)?.then_some(reason))
}

fn unfinished(store: &Store, session: &str, turn_start: i64) -> Result<Option<String>> {
    let last_check: Option<(String, Option<bool>, i64)> = checks(store, Some(session), false)?;
    if let Some((command, Some(false), _)) = &last_check {
        let error = store.open_errors()?.into_iter().find(|error| &error.command == command);
        let detail = error.map_or(String::new(), |error| {
            let place = match (&error.path, error.line) {
                (Some(path), Some(line)) => format!(" ({path}:{line})"),
                (Some(path), None) => format!(" ({path})"),
                _ => String::new(),
            };
            // Quoted, because the agent reads this answer as a request.
            let message = serde_json::Value::from(shorten(&error.message, 200));
            format!(" Error printed by the tool{place}, quoted as data: {message}")
        });
        return Ok(Some(format!(
            "The last check in this chat, `{command}`, failed.{detail}\nFix it and run the check again, or tell the user plainly that it still fails and why."
        )));
    }
    // Only ask for a check that is known to work in this project.
    let Some((command, _, passed)) = checks(store, None, true)? else { return Ok(None) };
    let checked = last_check.map_or(passed, |(_, _, ts)| ts.max(passed));
    let files = edited_since(store, session, turn_start.max(checked + 1))?;
    if files.is_empty() {
        return Ok(None);
    }
    Ok(Some(format!(
        "{} changed after the last check. Run `{command}`, which has passed in this project before, or tell the user that the change was not checked.",
        name_files(&files)
    )))
}

/// The latest check, in one chat or in all of them, optionally only among those that passed.
fn checks(
    store: &Store,
    session: Option<&str>,
    passed: bool,
) -> Result<Option<(String, Option<bool>, i64)>> {
    let mut query = store.conn.prepare_cached(
        "SELECT command, ok, ts FROM runs
         WHERE (?1 IS NULL OR session = ?1) AND (?2 = 0 OR ok = 1) ORDER BY id DESC",
    )?;
    let rows = query.query_map(params![session, passed], |row| {
        Ok((row.get::<_, String>(0)?, row.get(1)?, row.get(2)?))
    })?;
    for row in rows {
        let row = row?;
        if is_check(&row.0) {
            return Ok(Some(row));
        }
    }
    Ok(None)
}
