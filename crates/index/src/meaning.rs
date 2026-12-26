//! Keeps what the files say about themselves up to date in the memory, and gives it to their folders and to the
//! project. What agents and people wrote is kept elsewhere and always counts more.

use crate::about::{About, about, is_manifest};
use anyhow::Result;
use std::{
    collections::{HashMap, HashSet},
    thread,
    time::Instant,
};
use store::{Found, Store};

/// The rules in `about`. Change the number when they find others: the files are then read again once.
const RULES_KEY: (&str, &str) = ("memorie-index-about", "2");
/// Where the memory keeps that a README, a manifest or a main module changed.
const PLACES_KEY: (&str, &str) = ("memorie-index-places", "pending");
const BATCH: usize = 256;
const WORKERS: usize = 8;

/// Saves what a file says. Part of the transaction that saves the file.
pub fn save(store: &Store, path: &str, about: &About, hash: &str) -> Result<()> {
    store.prepare_found()?;
    let new = Found { subject: format!("file:{path}"), purpose: about.file.clone(), place: about.place.clone(), hash: hash.to_owned() };
    if store.set_found(&new)? {
        left(store, path)?;
    }
    Ok(())
}

/// Call it for a file that changed or left: what it said about its folder may no longer hold.
pub fn left(store: &Store, path: &str) -> Result<()> {
    if may_speak_for_a_place(store, path) {
        store.mark_sent(PLACES_KEY.0, PLACES_KEY.1)?;
    }
    Ok(())
}

/// Reads the files of a memory made before this existed, or by other rules, and then settles the places.
/// Stops at the deadline; the next call goes on.
pub fn settle(store: &Store, deadline: Instant) -> Result<bool> {
    store.prepare_found()?;
    if !store.was_sent(RULES_KEY.0, RULES_KEY.1)? {
        store.atomic(|| {
            // An empty hash is of no file, so every one that was not read by these rules is read again.
            if store.conn.query_row("SELECT EXISTS (SELECT 1 FROM sent WHERE session = ?1)", [RULES_KEY.0], |row| row.get(0))? {
                store.conn.execute("UPDATE found_purposes SET hash = ''", [])?;
                store.clear_sent(RULES_KEY.0)?;
            }
            store.mark_sent(PLACES_KEY.0, PLACES_KEY.1)?;
            store.mark_sent(RULES_KEY.0, RULES_KEY.1)
        })?;
    }
    let missing: Vec<(String, String)> = store
        .conn
        .prepare_cached(
            "SELECT path, hash FROM files WHERE hash != '' AND NOT EXISTS
               (SELECT 1 FROM found_purposes f WHERE f.subject = 'file:' || path AND f.hash = files.hash)",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut settled = false;
    for some in missing.chunks(BATCH) {
        if Instant::now() >= deadline {
            return Ok(settled);
        }
        let root = store.root.as_path();
        let found: Vec<Option<About>> = thread::scope(|scope| {
            let parts: Vec<_> = some
                .chunks(some.len().div_ceil(WORKERS))
                .map(|part| {
                    scope.spawn(move || {
                        part.iter()
                            .map(|(path, hash)| {
                                let (now, text) = crate::read_text(&root.join(path))?;
                                (now == *hash).then(|| about(path, &digest::redact(&text)))
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            parts.into_iter().flat_map(|part| part.join().unwrap_or_default()).collect()
        });
        store.atomic(|| {
            for ((path, hash), about) in some.iter().zip(&found) {
                if let Some(about) = about {
                    save(store, path, about, hash)?;
                    settled = true;
                }
            }
            Ok(())
        })?;
    }
    Ok(settle_places(store)? || settled)
}

/// Gives every folder and the project the words of the file that opens them, when one of those changed.
pub fn settle_places(store: &Store) -> Result<bool> {
    if !store.was_sent(PLACES_KEY.0, PLACES_KEY.1)? {
        return Ok(false);
    }
    store.prepare_found()?;
    store.atomic(|| {
        store.clear_sent(PLACES_KEY.0)?;
        store.conn.execute(
            "DELETE FROM found_purposes WHERE subject LIKE 'file:%' AND substr(subject, 6) NOT IN (SELECT path FROM files)",
            [],
        )?;
        let all = store.found()?;
        let files = all.iter().filter_map(|found| found.subject.strip_prefix("file:"));
        let folders: HashSet<&str> = files.flat_map(|path| path.match_indices('/').map(|(at, _)| &path[..at])).collect();
        let mut best: HashMap<String, (usize, &Found)> = HashMap::new();
        for found in all.iter().filter(|found| !found.place.is_empty()) {
            let Some(path) = found.subject.strip_prefix("file:") else { continue };
            let place = place_of(path);
            if let Some((subject, rank)) = place.filter(|(subject, _)| subject.strip_prefix("folder:").is_none_or(|folder| folders.contains(folder))) {
                let entry = best.entry(subject).or_insert((rank, found));
                if (rank, &found.subject) < (entry.0, &entry.1.subject) {
                    *entry = (rank, found);
                }
            }
        }
        let mut changed = false;
        for old in all.iter().filter(|found| !found.subject.starts_with("file:") && !best.contains_key(&found.subject)) {
            store.conn.execute("DELETE FROM found_purposes WHERE subject = ?1", [&old.subject])?;
            changed = true;
        }
        for (subject, (_, found)) in &best {
            changed |= store.set_found(&Found { subject: subject.clone(), purpose: found.place.clone(), ..Found::default() })?;
        }
        Ok(changed)
    })
}

/// The folder or project a file speaks for, and how well: the lowest number wins.
fn place_of(path: &str) -> Option<(String, usize)> {
    let lower = path.to_lowercase();
    let name = lower.rsplit('/').next().unwrap_or_default();
    let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
    let mut rank = match name {
        "memorie.md" if folder.is_empty() => 0,
        name if is_manifest(name) => 1,
        "readme.md" | "readme" | "readme.rst" | "readme.txt" | "readme.markdown" | "readme.mdx" | "readme.adoc" | "skill.md" => 2,
        "lib.rs" | "mod.rs" | "__init__.py" | "doc.go" | "package-info.java" => 3,
        "main.rs" | "index.ts" | "index.tsx" | "index.js" | "index.mjs" | "index.jsx" | "main.go" | "main.py" | "__main__.py" | "main.ts" | "main.js" => 4,
        "index.html" => 5,
        _ => {
            // `shop.rs` opens the folder `shop`; whoever asks checks that there is one.
            let module = path.strip_suffix(".rs")?;
            return Some((format!("folder:{module}"), 3));
        }
    };
    // `src` only holds the code of the folder above it, which is the one worth a name.
    let folder = match folder.strip_suffix("/src") {
        Some(above) => {
            rank += 5;
            above
        }
        None if folder == "src" && matches!(name, "lib.rs" | "main.rs") => {
            rank += 5;
            ""
        }
        None => folder,
    };
    Some((if folder.is_empty() { "project".to_owned() } else { format!("folder:{folder}") }, rank))
}

fn may_speak_for_a_place(store: &Store, path: &str) -> bool {
    match place_of(path) {
        Some((subject, _)) if path.ends_with(".rs") => {
            let is_module = subject == "project" || store.root.join(subject.trim_start_matches("folder:")).is_dir();
            is_module || path.rsplit_once('/').is_some_and(|(folder, _)| store.root.join(format!("{folder}.rs")).is_file())
        }
        Some(_) => true,
        None => false,
    }
}
