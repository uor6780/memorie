//! Finds notes that may be old because a name they quote is no longer anywhere in the project.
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
            .prepare_cached(&format!("SELECT id, ts, text FROM notes WHERE status = 'current' AND kind IN {KINDS}"))?;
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
/// that left one may be in another.
pub fn settle(store: &Store) -> Result<()> {
    let (left, marked) = (items(store, LEFT)?, items(store, MARKED)?);
    if left.is_empty() && marked.is_empty() {
        return Ok(());
    }
    store.atomic(|| {
        for (id, name) in &left {
            if !is_present(store, name)? {
                let changed = store
                    .conn
                    .prepare_cached("UPDATE notes SET status = 'stale' WHERE id = ?1 AND status = 'current'")?
                    .execute([id])?;
                if changed > 0 {
                    store.mark_sent(MARKED, &format!("{id} {name}"))?;
                }
            }
            forget(store, LEFT, *id, name)?;
        }
        for (id, name) in &marked {
            if is_present(store, name)? {
                // A finding about another version of its file stays marked for that.
                store
                    .conn
                    .prepare_cached(
                        "UPDATE notes SET status = 'current' WHERE id = ?1 AND status = 'stale' AND NOT
                           (kind = 'finding' AND EXISTS (SELECT 1 FROM note_files JOIN files USING (path)
                             WHERE note_id = ?1 AND note_files.hash NOT IN ('', files.hash)))",
                    )?
                    .execute([id])?;
                forget(store, MARKED, *id, name)?;
            }
        }
        Ok(())
    })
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
