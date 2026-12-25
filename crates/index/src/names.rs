//! Finds notes that may be old: a file they cite has changed, or a name they quote is no longer anywhere in
//! the project. A mark made here is taken back when its cause goes.
//!
//! A finding about `pay_twice` may be settled by a change in any file, so the version of the files it
//! cites is not enough. When the last place with that name goes, the note is marked as possibly old. If
//! the name comes back, so does the note. Decisions and failed attempts are left alone: applying the one
//! and undoing the other is what removes those names.

use anyhow::Result;
use regex::Regex;
use rusqlite::params;
use std::{collections::HashMap, sync::LazyLock};
use store::Store;

/// Where the memory keeps `<note> <name>`: names that left a file, and notes marked because of one.
const LEFT: &str = "memorie-index-left";
const MARKED: &str = "memorie-index-marked";
/// Where it keeps the notes marked because a file they cite changed.
const CHANGED: &str = "memorie-index-changed";
const KINDS: &str = "('finding', 'todo')";
const MIN_NAME: usize = 4;

/// Something in backticks, a name with an underscore, or a call.
static QUOTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"`([^`\s]{1,120})`|\b([A-Za-z]\w*_\w+)\b|\b([A-Za-z]\w*)\(\)").expect("valid pattern")
});

/// The names that current notes quote, with the notes and when each was written.
pub struct Names(HashMap<String, Vec<(i64, i64)>>);

impl Names {
    pub fn read(store: &Store) -> Result<Self> {
        let mut names: HashMap<String, Vec<(i64, i64)>> = HashMap::new();
        let mut query = store
            .conn
            .prepare_cached(&format!("SELECT id, ts, text FROM notes WHERE status != 'superseded' AND kind IN {KINDS}"))?;
        let notes = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get::<_, String>(2)?)))?;
        for note in notes {
            let (id, ts, text) = note?;
            for name in quoted(&text) {
                let notes = names.entry(name).or_default();
                if !notes.contains(&(id, ts)) {
                    notes.push((id, ts));
                }
            }
        }
        Ok(Self(names))
    }

    /// Writes down the names that the file at `path` had in the memory and `now` does not. A note written
    /// after `changed` already knew. Call it before the old text is replaced.
    pub fn left(&self, store: &Store, path: &str, now: &[&str], changed: Option<i64>) -> Result<()> {
        if self.0.is_empty() {
            return Ok(());
        }
        let mut query = store.conn.prepare_cached("SELECT body FROM chunks WHERE kind = 'file' AND ref = ?1")?;
        let before = query.query_map([path], |row| row.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        for (name, notes) in &self.0 {
            if now.iter().any(|text| has_word(text, name)) || !before.iter().any(|text| has_word(text, name)) {
                continue;
            }
            for (id, ts) in notes {
                if changed.is_none_or(|changed| *ts <= changed) {
                    store.mark_sent(LEFT, &format!("{id} {name}"))?;
                }
            }
        }
        Ok(())
    }
}

/// Decides on the names written down. The memory has to be up to date with every file, because a name
/// that left one may be in another. Returns whether any note changed.
pub fn settle(store: &Store) -> Result<bool> {
    let (left, marked) = (items(store, LEFT)?, items(store, MARKED)?);
    if left.is_empty() && marked.is_empty() {
        return Ok(false);
    }
    store.atomic(|| {
        let mut settled = false;
        for (id, name) in &left {
            if !is_present(store, name)? {
                let changed = store
                    .conn
                    .prepare_cached(
                        "UPDATE notes SET status = 'stale' WHERE id = ?1 AND (status = 'current' OR
                           status = 'stale' AND EXISTS (SELECT 1 FROM sent WHERE session = ?2 AND item = CAST(?1 AS TEXT)))",
                    )?
                    .execute(params![id, CHANGED])?;
                if changed > 0 {
                    settled = true;
                    store.mark_sent(MARKED, &format!("{id} {name}"))?;
                }
            }
            forget(store, LEFT, *id, name)?;
        }
        for (id, name) in &marked {
            if is_present(store, name)? {
                // A finding about another version of its file stays marked for that.
                let changed = store
                    .conn
                    .prepare_cached(
                        "UPDATE notes SET status = 'current' WHERE id = ?1 AND status = 'stale' AND NOT
                           (kind = 'finding' AND EXISTS (SELECT 1 FROM note_files JOIN files USING (path)
                             WHERE note_id = ?1 AND note_files.hash NOT IN ('', files.hash)))",
                    )?
                    .execute([id])?;
                settled |= changed > 0;
                forget(store, MARKED, *id, name)?;
            }
        }
        Ok(settled)
    })
}

/// A finding tied to another version of the file may no longer be true, until the file is as it was: a
/// branch may come and go. A decision, a failed attempt or a task stays true when the code changes, often
/// because of it. Call it once the file is saved.
pub fn compare_versions(store: &Store, path: &str, hash: &str) -> Result<()> {
    let mut query = store.conn.prepare_cached(
        "SELECT note_id FROM note_files JOIN notes ON id = note_id
         WHERE path = ?1 AND hash NOT IN ('', ?2) AND kind = 'finding' AND (status = 'current' OR
           status = 'stale' AND EXISTS (SELECT 1 FROM sent WHERE session = ?3 AND item LIKE note_id || ' %'))",
    )?;
    let marked: Vec<i64> = query.query_map(params![path, hash, MARKED], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
    for id in marked {
        store.note_set_status(id, "stale")?;
        store.mark_sent(CHANGED, &id.to_string())?;
    }
    let mut query = store.conn.prepare_cached(
        "SELECT note_id FROM note_files WHERE path = ?1 AND hash = ?2
           AND EXISTS (SELECT 1 FROM sent WHERE session = ?3 AND item = CAST(note_id AS TEXT))
           AND NOT EXISTS (SELECT 1 FROM note_files other LEFT JOIN files USING (path)
             WHERE other.note_id = note_files.note_id AND other.hash NOT IN ('', COALESCE(files.hash, '')))",
    )?;
    let as_before: Vec<i64> = query.query_map(params![path, hash, CHANGED], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
    for id in as_before {
        // One marked for a name too waits for that name.
        store
            .conn
            .prepare_cached(
                "UPDATE notes SET status = 'current' WHERE id = ?1 AND status = 'stale'
                   AND NOT EXISTS (SELECT 1 FROM sent WHERE session = ?2 AND item LIKE ?1 || ' %')",
            )?
            .execute(params![id, MARKED])?;
        store
            .conn
            .prepare_cached("DELETE FROM sent WHERE session = ?1 AND item = ?2")?
            .execute(params![CHANGED, id.to_string()])?;
    }
    Ok(())
}

/// Keeps which notes were marked when the file at `path` left, because the memory forgets it as soon as
/// the file is back. Call it before.
pub fn remember_gone(store: &Store, path: &str) -> Result<()> {
    store
        .conn
        .prepare_cached(
            "INSERT OR IGNORE INTO sent (session, item)
             SELECT ?1, CAST(each.value AS TEXT) FROM gone, json_each(gone.staled) each WHERE gone.path = ?2",
        )?
        .execute([CHANGED, path])?;
    Ok(())
}

fn items(store: &Store, list: &str) -> Result<Vec<(i64, String)>> {
    let mut query = store.conn.prepare_cached("SELECT item FROM sent WHERE session = ?1")?;
    let items = query.query_map([list], |row| row.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(items
        .iter()
        .filter_map(|item| item.split_once(' ').and_then(|(id, name)| Some((id.parse().ok()?, name.to_owned()))))
        .collect())
}

fn forget(store: &Store, list: &str, id: i64, name: &str) -> Result<()> {
    store
        .conn
        .prepare_cached("DELETE FROM sent WHERE session = ?1 AND item = ?2")?
        .execute(params![list, format!("{id} {name}")])?;
    Ok(())
}

fn is_present(store: &Store, name: &str) -> Result<bool> {
    let mut query = store.conn.prepare_cached(
        "SELECT body FROM chunks WHERE kind = 'file' AND id IN
           (SELECT rowid FROM chunks_fts WHERE chunks_fts MATCH ?1)",
    )?;
    let mut rows = query.query([format!("body : \"{name}\"")])?;
    while let Some(row) = rows.next()? {
        if has_word(row.get_ref(0)?.as_str()?, name) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn quoted(text: &str) -> impl Iterator<Item = String> {
    QUOTED.captures_iter(text).filter_map(|found| {
        let name = match found.get(1) {
            Some(code) => {
                let code = code.as_str().trim_start_matches('-');
                let (name, is_call) = code.split_once('(').map_or((code, false), |(name, _)| (name, true));
                let name = name.rsplit("::").next().unwrap_or(name);
                // `price.total()` is a call, but `price.json` is a file.
                if is_call { name.rsplit('.').next().unwrap_or(name) } else { name }
            }
            None => found.get(2).or_else(|| found.get(3))?.as_str(),
        };
        let plain = name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
        (plain && name.len() >= MIN_NAME && name.bytes().any(|byte| byte.is_ascii_alphabetic())).then(|| name.to_owned())
    })
}

fn has_word(text: &str, word: &str) -> bool {
    let part = |byte: Option<&u8>| byte.is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_');
    let bytes = text.as_bytes();
    text.match_indices(word)
        .any(|(at, _)| !part(at.checked_sub(1).and_then(|before| bytes.get(before))) && !part(bytes.get(at + word.len())))
}

#[cfg(test)]
mod tests {
    use super::quoted;

    #[test]
    fn picks_names_and_not_words_or_files() {
        let text = "`Cart::pay_twice(x)` and total_due break; see refund(), `--dry-run`, `price.total()`, `a.json`, `src/a.rs`, `x`, `two words` and Shopify.";
        assert_eq!(quoted(text).collect::<Vec<_>>(), ["pay_twice", "total_due", "refund", "dry-run", "total"]);
    }
}
