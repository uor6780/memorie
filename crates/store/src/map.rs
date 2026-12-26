//! What agents and people say the project means: purposes, relations and flows.

use crate::{Flow, NewFlow, NewPurpose, NewRelation, Purpose, Relation, Store, now};
use anyhow::{Result, ensure};
use rusqlite::{Row, params, types::Type};
use std::collections::{HashMap, HashSet};

pub const RELATION_KINDS: [&str; 7] =
    ["uses", "tests", "configures", "documents", "stores", "triggers", "related"];

/// Who the words found in the files themselves are from. No agent can have this name.
pub const AUTOMATIC: &str = "automatic";

/// Kept apart from what agents and people wrote, which is what counts, is shared and is never replaced by
/// these. Added without a new version, so older apps keep working with the memory. A file that says nothing
/// has an empty row, so that it is not read again. `place` is what it says about its folder or project.
const FOUND_TABLE: &str = "CREATE TABLE IF NOT EXISTS found_purposes (
  subject TEXT PRIMARY KEY,
  purpose TEXT NOT NULL,
  place TEXT NOT NULL DEFAULT '',
  hash TEXT NOT NULL DEFAULT ''
) WITHOUT ROWID";

/// What a file, a folder or the project says about itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub subject: String,
    pub purpose: String,
    pub place: String,
    /// The file's when it was read; empty for the project and its folders.
    pub hash: String,
}

const PURPOSES: &str = "SELECT p.subject, p.purpose, p.keywords, p.author, p.ts, p.hash,
        p.hash != '' AND p.hash IS NOT f.hash
     FROM purposes p LEFT JOIN files f
       ON f.path = CASE WHEN p.subject LIKE 'file:%' THEN substr(p.subject, 6) END";

/// Callers redact secrets and check that the paths exist. Each `set_` returns false when nothing
/// changed, and then keeps the first author and date.
impl Store {
    pub fn set_purpose(&self, new: &NewPurpose) -> Result<bool> {
        let subject = new.subject.as_str();
        let path = subject.strip_prefix("file:").or_else(|| subject.strip_prefix("folder:"));
        ensure!(
            subject == "project" || path.is_some_and(|path| !path.is_empty()),
            "unknown subject '{subject}' (use project, folder:<path> or file:<path>)"
        );
        let purpose = new.purpose.trim();
        ensure!(!purpose.is_empty(), "the purpose is empty");
        let changed = self
            .conn
            .prepare_cached(
                "INSERT INTO purposes (subject, purpose, keywords, author, ts, hash)
                 VALUES (?1, ?2, ?3, ?4, ?5,
                         COALESCE((SELECT hash FROM files
                                   WHERE ?1 LIKE 'file:%' AND path = substr(?1, 6)), ''))
                 ON CONFLICT (subject) DO UPDATE SET
                   purpose = excluded.purpose, keywords = excluded.keywords,
                   author = excluded.author, ts = excluded.ts, hash = excluded.hash
                 WHERE purpose != excluded.purpose OR keywords != excluded.keywords
                    OR hash != excluded.hash",
            )?
            .execute(params![subject, purpose, new.keywords.join(", "), new.author, now()])?;
        Ok(changed > 0)
    }

    /// Makes room for what the files say about themselves. Returns false when there was already.
    pub fn prepare_found(&self) -> Result<bool> {
        if self.has_found()? {
            return Ok(false);
        }
        self.atomic(|| Ok(self.conn.execute_batch(FOUND_TABLE)?))?;
        Ok(true)
    }

    fn has_found(&self) -> Result<bool> {
        Ok(self.conn.prepare_cached("SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'found_purposes'")?.exists([])?)
    }

    /// Needs `prepare_found`.
    pub fn set_found(&self, new: &Found) -> Result<bool> {
        let changed = self
            .conn
            .prepare_cached(
                "INSERT INTO found_purposes (subject, purpose, place, hash) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (subject) DO UPDATE SET purpose = excluded.purpose, place = excluded.place, hash = excluded.hash
                 WHERE purpose != excluded.purpose OR place != excluded.place OR hash != excluded.hash",
            )?
            .execute(params![new.subject, new.purpose, new.place, new.hash])?;
        Ok(changed > 0)
    }

    /// Everything found, also of files that say nothing or changed since. Needs `prepare_found`.
    pub fn found(&self) -> Result<Vec<Found>> {
        self.rows("SELECT subject, purpose, place, hash FROM found_purposes", [], read_found)
    }

    /// What the files say about themselves where no agent or person described them.
    pub fn found_purposes(&self) -> Result<Vec<Purpose>> {
        if !self.has_found()? {
            return Ok(Vec::new());
        }
        let hashes: HashMap<String, String> = self.rows("SELECT path, hash FROM files", [], |row| Ok((row.get(0)?, row.get(1)?)))?.into_iter().collect();
        let folders: HashSet<&str> = hashes.keys().flat_map(|path| path.match_indices('/').map(|(at, _)| &path[..at])).collect();
        let found = self.rows(
            "SELECT subject, purpose, place, hash FROM found_purposes
             WHERE purpose != '' AND subject NOT IN (SELECT subject FROM purposes) ORDER BY subject",
            [],
            read_found,
        )?;
        Ok(found
            .into_iter()
            .filter(|found| match found.subject.split_once(':') {
                Some(("file", path)) => hashes.get(path) == Some(&found.hash),
                Some((_, path)) => folders.contains(path),
                None => true,
            })
            .map(Purpose::from)
            .collect())
    }

    /// Those of agents and people first, then what the files say themselves, each ordered by subject.
    pub fn purposes(&self) -> Result<Vec<Purpose>> {
        let mut purposes = self.rows(&format!("{PURPOSES} ORDER BY p.subject"), [], read_purpose)?;
        let gone = self.gone()?;
        purposes.retain(|purpose| !gone.has_subject(&purpose.subject));
        purposes.extend(self.found_purposes()?);
        Ok(purposes)
    }

    /// What an agent or a person wrote.
    pub fn purpose(&self, subject: &str) -> Result<Option<Purpose>> {
        let found = self.rows(&format!("{PURPOSES} WHERE p.subject = ?1"), [subject], read_purpose)?.pop();
        Ok(if found.is_some() && self.gone()?.has_subject(subject) { None } else { found })
    }

    pub fn set_relation(&self, new: &NewRelation) -> Result<bool> {
        ensure!(!new.src.is_empty() && !new.dst.is_empty(), "a link needs both ends");
        ensure!(new.src != new.dst, "'{}' cannot link to itself", new.src);
        ensure!(
            RELATION_KINDS.contains(&new.kind.as_str()),
            "unknown link kind '{}' (use {})",
            new.kind,
            RELATION_KINDS.join(", ")
        );
        let changed = self
            .conn
            .prepare_cached(
                "INSERT INTO relations (src, dst, kind, why, author, ts)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT (src, dst, kind) DO UPDATE SET
                   why = excluded.why, author = excluded.author, ts = excluded.ts
                 WHERE why != excluded.why",
            )?
            .execute(params![new.src, new.dst, new.kind, new.why.trim(), new.author, now()])?;
        Ok(changed > 0)
    }

    /// Ordered by source, target and kind.
    pub fn relations(&self) -> Result<Vec<Relation>> {
        let mut relations = self.rows(
            "SELECT id, src, dst, kind, why, author, ts FROM relations ORDER BY src, dst, kind",
            [],
            |row| {
                Ok(Relation {
                    id: row.get(0)?,
                    src: row.get(1)?,
                    dst: row.get(2)?,
                    kind: row.get(3)?,
                    why: row.get(4)?,
                    author: row.get(5)?,
                    ts: row.get(6)?,
                })
            },
        )?;
        let gone = self.gone()?;
        relations.retain(|relation| !gone.has(&relation.src) && !gone.has(&relation.dst));
        Ok(relations)
    }

    /// A flow with the same name is replaced.
    pub fn set_flow(&self, new: &NewFlow) -> Result<bool> {
        let name = new.name.trim();
        ensure!(!name.is_empty(), "the flow has no name");
        ensure!(!new.steps.is_empty(), "the flow has no steps");
        // Saving again what is on view must not drop the steps of files that may come back.
        let same = self.flows()?.into_iter().any(|flow| {
            flow.name == name && flow.steps == new.steps && flow.why == new.why
        });
        if same {
            return Ok(false);
        }
        let changed = self
            .conn
            .prepare_cached(
                "INSERT INTO flows (name, steps, why, author, ts) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (name) DO UPDATE SET
                   steps = excluded.steps, why = excluded.why,
                   author = excluded.author, ts = excluded.ts
                 WHERE steps != excluded.steps OR why IS NOT excluded.why",
            )?
            .execute(params![name, serde_json::to_string(&new.steps)?, new.why, new.author, now()])?;
        Ok(changed > 0)
    }

    /// Ordered by name, without the steps in files that are gone.
    pub fn flows(&self) -> Result<Vec<Flow>> {
        let mut flows = self.rows("SELECT id, name, steps, why, author, ts FROM flows ORDER BY name", [], |row| {
            Ok(Flow {
                id: row.get(0)?,
                name: row.get(1)?,
                steps: serde_json::from_str(&row.get::<_, String>(2)?).map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(2, Type::Text, Box::new(error))
                })?,
                why: row.get(3)?,
                author: row.get(4)?,
                ts: row.get(5)?,
            })
        })?;
        let gone = self.gone()?;
        flows.iter_mut().for_each(|flow| flow.steps.retain(|step| !gone.has(&step.path)));
        flows.retain(|flow| !flow.steps.is_empty());
        Ok(flows)
    }
}

fn read_purpose(row: &Row<'_>) -> rusqlite::Result<Purpose> {
    Ok(Purpose {
        subject: row.get(0)?,
        purpose: row.get(1)?,
        keywords: row
            .get::<_, String>(2)?
            .split(", ")
            .filter(|word| !word.is_empty())
            .map(str::to_owned)
            .collect(),
        author: row.get(3)?,
        ts: row.get(4)?,
        hash: row.get(5)?,
        may_be_old: row.get(6)?,
        automatic: false,
    })
}

fn read_found(row: &Row<'_>) -> rusqlite::Result<Found> {
    Ok(Found { subject: row.get(0)?, purpose: row.get(1)?, place: row.get(2)?, hash: row.get(3)? })
}

impl From<Found> for Purpose {
    fn from(found: Found) -> Self {
        Self {
            subject: found.subject,
            purpose: found.purpose,
            keywords: Vec::new(),
            author: AUTOMATIC.to_owned(),
            ts: 0,
            hash: found.hash,
            may_be_old: false,
            automatic: true,
        }
    }
}
