//! Finds the proof that open errors are gone in what was already recorded and in the files as they are now.

use crate::{command::Command, place, proof::{self, Proof}};
use anyhow::Result;
use regex::Regex;
use rusqlite::params;
use std::{collections::HashMap, fs, path::Path, sync::LazyLock, time::Instant};
use store::{ErrorRow, Store, registry};

/// The output of a command is saved right before its result.
const TOGETHER_MS: i64 = 2_000;
const MAX_RUNS: i64 = 300;
const MAX_OUTPUT: usize = 400_000;
/// Lines of a saved command and its output among which the output may start.
const MAX_LINES: usize = 100;
/// Files read to be sure that a test is nowhere else.
const MAX_FILES: usize = 4_000;
const MAX_FILE: i64 = 1 << 20;

static MISSING_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\[E\d{4}\] (?:cannot find|unresolved import|failed to resolve|use of undeclared|use of unresolved)[^`]*`([\w:]+)`").unwrap()
});
/// Names made by a macro are not in the text.
static MAKES_NAMES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"macro_rules!|\bpaste!|\brstest\b|\btest_case\b|\bproptest!|\bparameterized\b|\bseq!").unwrap());

struct Run {
    session: String,
    command: String,
    ts: i64,
    proofs: Option<Vec<Proof>>,
}

/// Each open error that is gone, with the proof. Changes nothing, and stops at `until` with what it has.
pub fn settled(store: &Store, until: Instant) -> Result<Vec<(ErrorRow, String)>> {
    let open = store.open_errors()?;
    let Some(oldest) = open.iter().map(|error| error.last_ts).min() else { return Ok(Vec::new()) };
    let mut runs: Vec<Run> = store
        .conn
        .prepare("SELECT session, command, ts, ok FROM runs WHERE ts > ?1 ORDER BY id DESC LIMIT ?2")?
        .query_map(params![oldest, MAX_RUNS], |row| {
            let (command, ok): (String, Option<bool>) = (row.get(1)?, row.get(3)?);
            let proofs = (ok == Some(true)).then(|| proof::all_passed(&command, &store.root));
            Ok(Run { session: row.get(0)?, command, ts: row.get(2)?, proofs })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut outputs = Outputs::default();
    for run in &mut runs {
        if run.proofs.is_none() && Instant::now() < until {
            run.proofs = outputs.of(store, run)?;
        }
    }
    let compiled: Vec<(i64, Proof)> = store
        .errors(None)?
        .iter()
        .filter_map(|error| Some((error.last_ts, proof::of_failed_test(&store.root, error)?)))
        .collect();
    let mut found = Vec::new();
    for error in open {
        if Instant::now() >= until {
            break;
        }
        let from_runs = runs.iter().filter(|run| run.ts > error.last_ts).find_map(|run| {
            proof::settles(run.proofs.as_ref()?, &store.root, &error)
        });
        let why = from_runs
            .or_else(|| {
                let later = compiled.iter().filter(|(ts, _)| *ts > error.last_ts);
                later.into_iter().find_map(|(_, proof)| proof::settles(std::slice::from_ref(proof), &store.root, &error))
            })
            .or(gone(store, &error, until)?);
        if let Some(why) = why {
            found.push((error, why));
        }
    }
    Ok(found)
}

/// The outputs of commands stay in the project of the chat, which may be another one.
#[derive(Default)]
struct Outputs {
    others: Option<Vec<Store>>,
}

impl Outputs {
    fn of(&mut self, store: &Store, run: &Run) -> Result<Option<Vec<Proof>>> {
        if let Some(found) = read(store, run, &store.root)? {
            return Ok(Some(found));
        }
        let others = self.others.get_or_insert_with(|| {
            let known = registry::list().unwrap_or_default();
            // Another project's memory may be busy or damaged; this one goes on.
            let open = |root: &Path| {
                let other = Store::open(root).ok()?;
                other.conn.busy_timeout(std::time::Duration::from_millis(200)).ok()?;
                Some(other)
            };
            known.iter().filter(|other| other.root != store.root && other.root.is_dir()).take(20).filter_map(|other| open(&other.root)).collect()
        });
        Ok(others.iter().find_map(|other| read(other, run, &store.root).ok().flatten()))
    }
}

fn read(memory: &Store, run: &Run, root: &Path) -> Result<Option<Vec<Proof>>> {
    let bodies = memory
        .conn
        .prepare_cached(
            "SELECT body FROM events WHERE session = ?1 AND kind = 'tool' AND tool = 'Bash'
               AND ts BETWEEN ?2 AND ?3 ORDER BY ts DESC LIMIT 8",
        )?
        .query_map(params![run.session, run.ts - TOGETHER_MS, run.ts + 200], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    let mut found = None;
    for body in bodies.iter().filter(|body| body.len() <= MAX_OUTPUT).filter_map(|body| body.strip_prefix("$ ")) {
        // A command may have several lines, and its last ones may leave no trace in what was saved of it.
        for (at, _) in body.match_indices('\n').take(MAX_LINES) {
            let own = Command::parse(&body[..at]).canonical;
            // The saved command says in which folder the shell was, when that matters.
            let before = run.command.strip_suffix(&own).filter(|before| {
                !own.is_empty() && (before.is_empty() || before.starts_with("cd ") && before.ends_with(" && "))
            });
            let Some(before) = before else { continue };
            let proofs = proof::of_output(&format!("{before}{}", &body[..at]), root, &body[at + 1..]);
            if !proofs.is_empty() {
                return Ok(Some(proofs));
            }
            found = Some(proofs);
        }
    }
    Ok(found)
}

/// What the error is about is not in the project any more.
fn gone(store: &Store, error: &ErrorRow, until: Instant) -> Result<Option<String>> {
    let Some(path) = error.path.as_deref().filter(|path| Path::new(path).is_relative()) else { return Ok(None) };
    // An empty folder may be a disk that is not mounted.
    if !fs::read_dir(&store.root).is_ok_and(|mut entries| entries.next().is_some()) {
        return Ok(None);
    }
    let Ok(text) = fs::read_to_string(store.root.join(path)) else { return file_gone(store, error, path) };
    if let Some(found) = MISSING_NAME.captures(&error.message) {
        let name = found[1].rsplit("::").next().unwrap_or_default().to_owned();
        return Ok((!name.is_empty() && !has_word(&text, &name)).then(|| format!("`{name}` is no longer in {path}")));
    }
    let extension = path.rsplit('.').next().unwrap_or_default();
    let name = match extension {
        "rs" => proof::rust_test(error).and_then(|test| test.rsplit("::").next()),
        "py" => error.message.split_once(".py::").and_then(|(_, rest)| {
            let test = rest.split(": ").next()?.split('[').next()?;
            test.rsplit("::").next().filter(|name| name.starts_with("test"))
        }),
        _ => None,
    };
    let Some(name) = name.filter(|name| name.len() > 3) else { return Ok(None) };
    if has_word(&text, name) || MAKES_NAMES.is_match(&text) {
        return Ok(None);
    }
    let files: HashMap<String, i64> = store.files()?.into_iter().map(|file| (file.path, file.size)).collect();
    let others: Vec<_> = files.iter().filter(|(other, _)| other.rsplit('.').next() == Some(extension)).collect();
    if others.len() > MAX_FILES || !files.contains_key(path) {
        return Ok(None);
    }
    for (other, size) in others {
        // Not read, or in the way of reading: it may be there.
        if *size > MAX_FILE || Instant::now() >= until {
            return Ok(None);
        }
        let Ok(text) = fs::read_to_string(store.root.join(other)) else { return Ok(None) };
        if has_word(&text, name) {
            return Ok(None);
        }
    }
    Ok(Some(format!("the test {name} no longer exists")))
}

/// A tool may print a path from another folder, so the file must not be there under any other either.
fn file_gone(store: &Store, error: &ErrorRow, path: &str) -> Result<Option<String>> {
    let is_missing = |folder: &Path| matches!(folder.join(path).try_exists(), Ok(false));
    let folders: Option<Vec<_>> = place::checks(&error.command, &store.root).into_iter().map(|check| check.folder).collect();
    let Some(folders) = folders.filter(|folders| !folders.is_empty()) else { return Ok(None) };
    if !is_missing(&store.root) || !folders.iter().all(|folder| folder.is_dir() && is_missing(folder)) {
        return Ok(None);
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    let is_known = store.files()?.iter().any(|file| file.path.rsplit('/').next() == Some(name));
    Ok((!is_known).then(|| format!("{path} no longer exists")))
}

fn has_word(text: &str, name: &str) -> bool {
    Regex::new(&format!(r"\b{}\b", regex::escape(name))).map_or(true, |find| find.is_match(text))
}
