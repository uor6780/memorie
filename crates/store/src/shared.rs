//! What another computer said about the project, saved with its own author and date.

use crate::{FlowStep, NewNote, NewPurpose, NewRelation, NewFlow, Store};
use anyhow::Result;
use rusqlite::params;

/// Callers check and clean everything, and run these in one `atomic` call.
impl Store {
    pub fn put_purpose(&self, new: &NewPurpose, ts: i64) -> Result<()> {
        self.conn.prepare_cached(
            "INSERT OR REPLACE INTO purposes (subject, purpose, keywords, author, ts, hash)
             VALUES (?1, ?2, ?3, ?4, ?5, COALESCE((SELECT hash FROM files
                     WHERE ?1 LIKE 'file:%' AND path = substr(?1, 6)), ''))",
        )?
        .execute(params![new.subject, new.purpose, new.keywords.join(", "), new.author, ts])?;
        self.purpose_changed(&new.subject)
    }

    pub fn drop_purpose(&self, subject: &str) -> Result<()> {
        self.conn.execute("DELETE FROM purposes WHERE subject = ?1", [subject])?;
        self.purpose_changed(subject)
    }

    fn purpose_changed(&self, subject: &str) -> Result<()> {
        let Some((kind, path)) = subject.split_once(':') else { return Ok(()) };
        const OLD: &str = "SELECT id FROM chunks WHERE kind = 'file' AND ref = ?1 AND line_start IS NULL";
        self.conn.execute(&format!("DELETE FROM chunks_fts WHERE rowid IN ({OLD})"), [path])?;
        self.conn.execute(&format!("DELETE FROM chunks WHERE id IN ({OLD})"), [path])?;
        // Only the folders of a path are looked at, so a folder needs something inside it.
        if kind == "folder" { self.index_purposes(&format!("{path}/.")) } else { self.index_purposes(path) }
    }

    pub fn put_relation(&self, new: &NewRelation, ts: i64) -> Result<()> {
        self.conn.prepare_cached(
            "INSERT INTO relations (src, dst, kind, why, author, ts) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (src, dst, kind) DO UPDATE SET
               why = excluded.why, author = excluded.author, ts = excluded.ts",
        )?
        .execute(params![new.src, new.dst, new.kind, new.why, new.author, ts])?;
        Ok(())
    }

    pub fn drop_relation(&self, src: &str, dst: &str, kind: &str) -> Result<()> {
        self.conn.execute("DELETE FROM relations WHERE src = ?1 AND dst = ?2 AND kind = ?3", [src, dst, kind])?;
        Ok(())
    }

    pub fn put_flow(&self, new: &NewFlow, ts: i64) -> Result<()> {
        self.conn.prepare_cached(
            "INSERT INTO flows (name, steps, why, author, ts) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (name) DO UPDATE SET steps = excluded.steps, why = excluded.why,
               author = excluded.author, ts = excluded.ts",
        )?
        .execute(params![new.name, serde_json::to_string(&new.steps)?, new.why, new.author, ts])?;
        Ok(())
    }

    pub fn drop_flow(&self, name: &str) -> Result<()> {
        self.conn.execute("DELETE FROM flows WHERE name = ?1", [name])?;
        Ok(())
    }

    /// Saves a note, or gives the one with id `known` these details. Returns its id.
    pub fn put_note(&self, known: Option<i64>, new: &NewNote, ts: i64) -> Result<i64> {
        let id = match known {
            Some(id) => id,
            None => self.add_note(new)?,
        };
        self.conn.execute(
            "UPDATE notes SET why = ?2, keywords = ?3, author = ?4, ts = ?5, status = 'current' WHERE id = ?1",
            params![id, new.why, new.keywords.join(", "), new.author, ts],
        )?;
        let old: Vec<String> =
            self.rows("SELECT path FROM note_files WHERE note_id = ?1", [id], |row| row.get(0))?;
        for path in old.iter().filter(|path| !new.files.contains(path)) {
            self.conn.execute("DELETE FROM note_files WHERE note_id = ?1 AND path = ?2", params![id, path])?;
        }
        for path in &new.files {
            self.conn.execute(
                "INSERT OR IGNORE INTO note_files (note_id, path, hash)
                 VALUES (?1, ?2, COALESCE((SELECT hash FROM files WHERE path = ?2), ''))",
                params![id, path],
            )?;
        }
        if let Some(note) = self.note(id)? {
            self.index_note(&note)?;
        }
        Ok(id)
    }

    /// Every purpose, also of files this copy lacks now: subject, purpose, keywords, author and date.
    pub fn all_purposes(&self) -> Result<Vec<(NewPurpose, i64)>> {
        self.rows("SELECT subject, purpose, keywords, author, ts FROM purposes", [], |row| {
            Ok((
                NewPurpose {
                    subject: row.get(0)?,
                    purpose: row.get(1)?,
                    keywords: list(&row.get::<_, String>(2)?),
                    author: row.get(3)?,
                },
                row.get(4)?,
            ))
        })
    }

    pub fn all_relations(&self) -> Result<Vec<(NewRelation, i64)>> {
        self.rows("SELECT src, dst, kind, why, author, ts FROM relations", [], |row| {
            Ok((
                NewRelation {
                    src: row.get(0)?,
                    dst: row.get(1)?,
                    kind: row.get(2)?,
                    why: row.get(3)?,
                    author: row.get(4)?,
                },
                row.get(5)?,
            ))
        })
    }

    pub fn all_flows(&self) -> Result<Vec<(NewFlow, i64)>> {
        self.rows("SELECT name, steps, why, author, ts FROM flows", [], |row| {
            let steps: Vec<FlowStep> = serde_json::from_str(&row.get::<_, String>(1)?).unwrap_or_default();
            Ok((NewFlow { name: row.get(0)?, steps, why: row.get(2)?, author: row.get(3)? }, row.get(4)?))
        })
    }

    /// Every note with its id, status and date, oldest first.
    pub fn all_notes(&self) -> Result<Vec<(i64, String, NewNote, i64)>> {
        let mut notes = self.rows(
            "SELECT id, status, kind, text, why, keywords, author, ts FROM notes ORDER BY id",
            [],
            |row| {
                let note = NewNote {
                    kind: row.get(2)?,
                    text: row.get(3)?,
                    why: row.get(4)?,
                    keywords: list(&row.get::<_, String>(5)?),
                    author: row.get(6)?,
                    ..NewNote::default()
                };
                Ok((row.get(0)?, row.get(1)?, note, row.get(7)?))
            },
        )?;
        for (id, _, note, _) in &mut notes {
            note.files =
                self.rows("SELECT path FROM note_files WHERE note_id = ?1 ORDER BY path", [*id], |row| row.get(0))?;
        }
        Ok(notes)
    }
}

fn list(words: &str) -> Vec<String> {
    words.split(", ").filter(|word| !word.is_empty()).map(str::to_owned).collect()
}
