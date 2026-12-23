//! Files that leave the project, come back or move, and the notices about it.

use crate::{FlowStep, Move, Note, Notice, Store, now};
use anyhow::Result;
use rusqlite::{OptionalExtension, params};
use std::collections::HashSet;

/// Changes this close together are told as one.
const SAME_NOTICE_MS: i64 = 2_000;
const MAX_PENDING: usize = 20;

/// Paths that are gone, and folders left with no file.
pub(crate) struct Gone(HashSet<String>);

impl Gone {
    pub(crate) fn has(&self, path: &str) -> bool {
        self.0.contains(path)
    }

    pub(crate) fn has_subject(&self, subject: &str) -> bool {
        subject.split_once(':').is_some_and(|(_, path)| self.has(path))
    }
}

fn folders(path: &str) -> impl Iterator<Item = &str> {
    path.rmatch_indices('/').map(|(at, _)| &path[..at])
}

impl Store {
    pub(crate) fn gone(&self) -> Result<Gone> {
        let mut gone: HashSet<String> =
            self.rows("SELECT path FROM gone", [], |row| row.get(0))?.into_iter().collect();
        if gone.is_empty() {
            return Ok(Gone(gone));
        }
        let live: Vec<String> = self.rows("SELECT path FROM files", [], |row| row.get(0))?;
        let live_folders: HashSet<&str> = live.iter().flat_map(|path| folders(path)).collect();
        let empty: Vec<String> = gone
            .iter()
            .flat_map(|path| folders(path))
            .filter(|folder| !live_folders.contains(folder))
            .map(str::to_owned)
            .collect();
        gone.extend(empty);
        Ok(Gone(gone))
    }

    /// Takes a file out of every live view and keeps what is known about it for its return.
    pub fn file_gone(&self, path: &str) -> Result<()> {
        self.atomic(|| {
            let staled: Vec<i64> = self.rows(
                "UPDATE notes SET status = 'stale' WHERE status = 'current' AND kind = 'finding'
                   AND id IN (SELECT note_id FROM note_files WHERE path = ?1 AND hash != '')
                 RETURNING id",
                [path],
                |row| row.get(0),
            )?;
            self.conn
                .prepare_cached(
                    "INSERT OR REPLACE INTO gone
                       (path, hash, edits, last_author, last_change_ts, last_change, staled, ts)
                     SELECT path, hash, edits, last_author, last_change_ts, last_change, ?2, ?3
                     FROM files WHERE path = ?1 AND (hash != '' OR
                       NOT EXISTS (SELECT 1 FROM gone WHERE path = ?1))",
                )?
                .execute(params![path, serde_json::to_string(&staled)?, now()])?;
            self.remove_file(path)?;
            self.conn.prepare_cached("DELETE FROM links WHERE dst = ?1")?.execute([path])?;
            for folder in folders(path) {
                if !self.has_files(folder)? {
                    self.drop_chunks("file", folder)?;
                }
            }
            for id in self.errors_in(path)? {
                self.drop_chunks("error", &id.to_string())?;
            }
            for id in self.notes_tied_to(path)? {
                if self.note(id)?.is_none() {
                    self.drop_chunks("note", &id.to_string())?;
                }
            }
            Ok(())
        })
    }

    /// Puts back what was known about a file. Call it once the file is saved again; `hash` is its
    /// content now. Returns false when nothing was kept for it.
    pub fn file_back(&self, path: &str, hash: &str) -> Result<bool> {
        self.atomic(|| {
            let staled: Option<String> = self
                .conn
                .prepare_cached("SELECT staled FROM gone WHERE path = ?1")?
                .query_row([path], |row| row.get(0))
                .optional()?;
            let Some(staled) = staled else { return Ok(false) };
            self.conn
                .prepare_cached(
                    "UPDATE files SET edits = files.edits + gone.edits,
                       last_author = COALESCE(files.last_author, gone.last_author),
                       last_change_ts = COALESCE(files.last_change_ts, gone.last_change_ts),
                       last_change = COALESCE(files.last_change, gone.last_change)
                     FROM gone WHERE gone.path = files.path AND files.path = ?1",
                )?
                .execute([path])?;
            self.conn.prepare_cached("DELETE FROM gone WHERE path = ?1")?.execute([path])?;
            for id in serde_json::from_str::<Vec<i64>>(&staled)? {
                self.conn
                    .prepare_cached(
                        "UPDATE notes SET status = 'current' WHERE id = ?1 AND status = 'stale'
                           AND EXISTS (SELECT 1 FROM note_files
                                       WHERE note_id = ?1 AND path = ?2 AND hash = ?3)",
                    )?
                    .execute(params![id, path, hash])?;
            }
            for id in self.notes_tied_to(path)? {
                if let Some(note) = self.note(id)? {
                    self.index_note(&note)?;
                }
            }
            for id in self.errors_in(path)? {
                self.index_error(id)?;
            }
            Ok(true)
        })
    }

    /// Carries what is known about `from` over to `to`, which has the same content and is saved.
    pub fn file_moved(&self, from: &str, to: &str) -> Result<()> {
        self.atomic(|| {
            if self.file(from)?.is_some() {
                self.file_gone(from)?;
            }
            let hash = self.file(to)?.map(|file| file.hash).unwrap_or_default();
            self.conn.execute("DELETE FROM gone WHERE path = ?1", [to])?;
            self.conn.execute("UPDATE gone SET path = ?2 WHERE path = ?1", [from, to])?;
            self.rename("file", from, to)?;
            for (table, column) in [("edits", "path"), ("errors", "path")] {
                self.conn.execute(
                    &format!("UPDATE {table} SET {column} = ?2 WHERE {column} = ?1"),
                    [from, to],
                )?;
            }
            self.conn.execute("UPDATE OR IGNORE note_files SET path = ?2 WHERE path = ?1", [from, to])?;
            self.conn.execute("DELETE FROM note_files WHERE path = ?1", [from])?;
            let flows: Vec<(i64, String)> =
                self.rows("SELECT id, steps FROM flows", [], |row| Ok((row.get(0)?, row.get(1)?)))?;
            for (id, steps) in flows {
                let mut steps: Vec<FlowStep> = serde_json::from_str(&steps)?;
                if steps.iter().any(|step| step.path == from) {
                    steps.iter_mut().filter(|step| step.path == from).for_each(|step| step.path = to.into());
                    self.conn.execute(
                        "UPDATE flows SET steps = ?2 WHERE id = ?1",
                        params![id, serde_json::to_string(&steps)?],
                    )?;
                }
            }
            self.file_back(to, &hash)?;
            Ok(())
        })
    }

    /// Carries the meaning of folders that moved whole. Call it once every file has moved.
    pub fn folders_moved(&self, moves: &[Move]) -> Result<()> {
        let mut pairs = HashSet::new();
        for Move { from, to } in moves {
            for (old, new) in folders(from).zip(folders(to)) {
                if from[old.len()..] != to[new.len()..] || old == new {
                    break;
                }
                pairs.insert((old, new));
            }
        }
        if pairs.is_empty() {
            return Ok(());
        }
        self.atomic(|| {
            let live: Vec<String> = self.rows("SELECT path FROM files", [], |row| row.get(0))?;
            let live: HashSet<&str> = live.iter().flat_map(|path| folders(path)).collect();
            pairs
                .iter()
                .filter(|(old, _)| !live.contains(old))
                .try_for_each(|(old, new)| self.rename("folder", old, new))
        })
    }

    fn rename(&self, subject: &str, from: &str, to: &str) -> Result<()> {
        let subjects = [format!("{subject}:{from}"), format!("{subject}:{to}")];
        self.conn.execute("UPDATE OR IGNORE purposes SET subject = ?2 WHERE subject = ?1", subjects)?;
        for column in ["src", "dst"] {
            self.conn.execute(
                &format!("UPDATE OR IGNORE relations SET {column} = ?2 WHERE {column} = ?1"),
                [from, to],
            )?;
        }
        self.conn.execute("DELETE FROM relations WHERE src = dst", [])?;
        if subject == "folder" {
            self.drop_chunks("file", from)?;
            self.index_purpose("folder", to)?;
        }
        Ok(())
    }

    /// Makes what a file and its folders are for searchable. Call it once the file is saved.
    pub fn index_purposes(&self, path: &str) -> Result<()> {
        self.index_purpose("file", path)?;
        folders(path).try_for_each(|folder| self.index_purpose("folder", folder))
    }

    /// The chunk with the purpose is the only one of its path without a line.
    fn index_purpose(&self, kind: &str, path: &str) -> Result<()> {
        let missing: Option<(String, String)> = self
            .conn
            .prepare_cached(
                "SELECT purpose, keywords FROM purposes WHERE subject = ?1 AND NOT EXISTS
                   (SELECT 1 FROM chunks WHERE kind = 'file' AND ref = ?2 AND line_start IS NULL)",
            )?
            .query_row([format!("{kind}:{path}").as_str(), path], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()?;
        if let Some((purpose, keywords)) = missing {
            let body = format!("{purpose}\n{keywords}");
            self.index_chunk("file", path, Some(path), &purpose, None, body.trim_end())?;
        }
        Ok(())
    }

    fn has_files(&self, folder: &str) -> Result<bool> {
        Ok(self
            .conn
            .prepare_cached("SELECT 1 FROM files WHERE path > ?1 || '/' AND path < ?1 || '0'")?
            .exists([folder])?)
    }

    /// Whether a file or a whole folder has left the project.
    pub(crate) fn has_left(&self, path: &str) -> Result<bool> {
        let left = self
            .conn
            .prepare_cached(
                "SELECT 1 FROM gone WHERE path = ?1 OR (path > ?1 || '/' AND path < ?1 || '0')",
            )?
            .exists([path])?;
        Ok(left && self.file(path)?.is_none() && !self.has_files(path)?)
    }

    fn errors_in(&self, path: &str) -> Result<Vec<i64>> {
        self.rows("SELECT id FROM errors WHERE path = ?1", [path], |row| row.get(0))
    }

    /// Files that were in the project with this content, to recognise one that moved. At most 50.
    pub fn paths_with_hash(&self, hash: &str) -> Result<Vec<String>> {
        self.rows(
            "SELECT path FROM gone WHERE hash = ?1 UNION SELECT path FROM files WHERE hash = ?1 LIMIT 50",
            [hash],
            |row| row.get(0),
        )
    }

    fn notes_tied_to(&self, path: &str) -> Result<Vec<i64>> {
        self.rows("SELECT note_id FROM note_files WHERE path = ?1", [path], |row| row.get(0))
    }

    pub(crate) fn index_note(&self, note: &Note) -> Result<()> {
        let id = note.id.to_string();
        self.drop_chunks("note", &id)?;
        let keywords = note.keywords.join(", ");
        let body = [Some(note.text.as_str()), note.why.as_deref(), Some(keywords.as_str())]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let path = note.files.first().map(|file| file.path.as_str());
        self.index_chunk("note", &id, path, &note.kind, None, &body)?;
        Ok(())
    }

    /// Leaves one notice about files that changed together.
    pub fn add_notice(&self, removed: &[String], moved: &[Move], restored: &[String]) -> Result<()> {
        if removed.is_empty() && moved.is_empty() && restored.is_empty() {
            return Ok(());
        }
        self.atomic(|| {
            let (mut removed, mut moved, mut restored) =
                (removed.to_vec(), moved.to_vec(), restored.to_vec());
            // Joining an earlier notice keeps its id, so the page updates the one it shows.
            let mut same = None;
            // A file back before anyone read that it left needs no notice at all.
            for notice in self.notices_pending()? {
                let returned: HashSet<&String> =
                    restored.iter().chain(moved.iter().map(|step| &step.from)).collect();
                let left: Vec<String> =
                    notice.removed.iter().filter(|path| !returned.contains(path)).cloned().collect();
                let recent = now() - notice.ts < SAME_NOTICE_MS;
                if left.len() == notice.removed.len() && !recent {
                    continue;
                }
                restored.retain(|path| !notice.removed.contains(path));
                self.conn.execute("DELETE FROM notices WHERE id = ?1", [notice.id])?;
                if recent {
                    same = Some(notice.id);
                    removed.splice(0..0, left);
                    moved.splice(0..0, notice.moved);
                    restored.splice(0..0, notice.restored);
                } else {
                    self.insert_notice(Some(notice.id), notice.ts, &left, &notice.moved, &notice.restored)?;
                }
            }
            // Another watcher of the same project may report the old place of a moved file as removed.
            removed.retain(|path| !moved.iter().any(|step| step.from == *path));
            for list in [&mut removed, &mut restored] {
                list.sort();
                list.dedup();
            }
            self.insert_notice(same, now(), &removed, &moved, &restored)?;
            self.conn.execute(
                "DELETE FROM notices WHERE seen = 1 AND ts < ?1",
                [now() - 7 * 24 * 3_600_000],
            )?;
            Ok(())
        })
    }

    fn insert_notice(
        &self,
        id: Option<i64>,
        ts: i64,
        removed: &[String],
        moved: &[Move],
        restored: &[String],
    ) -> Result<()> {
        let kind = match (removed.is_empty(), moved.is_empty(), restored.is_empty()) {
            (false, ..) => "removed",
            (_, false, _) => "moved",
            (.., false) => "restored",
            _ => return Ok(()),
        };
        self.conn.execute(
            "INSERT INTO notices (id, ts, kind, removed, moved, restored)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id,
                ts,
                kind,
                serde_json::to_string(removed)?,
                serde_json::to_string(moved)?,
                serde_json::to_string(restored)?
            ],
        )?;
        Ok(())
    }

    /// Notices nobody has seen, oldest first.
    pub fn notices_pending(&self) -> Result<Vec<Notice>> {
        let rows: Vec<(i64, i64, String, [String; 3])> = self.rows(
            &format!(
                "SELECT * FROM (SELECT id, ts, kind, removed, moved, restored FROM notices
                 WHERE seen = 0 ORDER BY id DESC LIMIT {MAX_PENDING}) ORDER BY id"
            ),
            [],
            |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, [row.get(3)?, row.get(4)?, row.get(5)?]))
            },
        )?;
        rows.into_iter()
            .map(|(id, ts, kind, [removed, moved, restored])| {
                Ok(Notice {
                    id,
                    ts,
                    kind,
                    removed: serde_json::from_str(&removed)?,
                    moved: serde_json::from_str(&moved)?,
                    restored: serde_json::from_str(&restored)?,
                })
            })
            .collect()
    }

    /// A seen notice is never returned again.
    pub fn notice_seen(&self, id: i64) -> Result<bool> {
        Ok(self.conn.execute("UPDATE notices SET seen = 1 WHERE id = ?1 AND seen = 0", [id])? > 0)
    }
}

impl Notice {
    /// Every path it is about, where the file is now or was last.
    pub fn paths(&self) -> Vec<&str> {
        let moved = self.moved.iter().map(|step| step.to.as_str());
        self.removed.iter().map(String::as_str).chain(moved).chain(self.restored.iter().map(String::as_str)).collect()
    }

    /// One short sentence for the person.
    pub fn text(&self) -> String {
        let named = |paths: &[String]| match paths {
            [path] => path.clone(),
            paths => format!("{} files", paths.len()),
        };
        let mut parts = Vec::new();
        if !self.removed.is_empty() {
            parts.push(format!("{} left the map", named(&self.removed)));
        }
        match self.moved.as_slice() {
            [] => {}
            [step] => parts.push(format!("{} moved to {}", step.from, step.to)),
            steps => parts.push(format!("{} files moved", steps.len())),
        }
        if !self.restored.is_empty() {
            parts.push(format!("{} came back with everything known", named(&self.restored)));
        }
        parts.join(", ")
    }
}
