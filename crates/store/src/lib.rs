//! One SQLite memory per project.

mod export;
mod live;
mod map;
mod paths;
mod place;
pub mod registry;
mod shared;
mod types;

pub use export::export;
pub use map::{AUTOMATIC, Found, RELATION_KINDS};
pub use paths::{data_dir, db_path, find_root, holds_secrets, is_off_limits, is_plain_path, is_temporary, private_dir, project_id};
pub use place::has_memory;
pub use types::*;

use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, ErrorCode, OptionalExtension, Row, params};
use std::{
    fs,
    path::{Component, Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const SCHEMA_VERSION: i64 = 3;
const BUSY_TIMEOUT: Duration = Duration::from_secs(3);
/// Room for the full output of tools in one memory. Past it, the oldest long ones are emptied.
const TOOL_BYTES: i64 = 256 << 20;
/// How many events pass between two looks at that room.
const TRIM_EVERY: i64 = 64;
/// Outputs emptied in one look, so the hook that does it stays quick. More than can arrive between two looks.
const TRIM_BATCH: i64 = 128;
/// Who already waited this long has something to save, not to look up, so it goes on waiting up to `LAST_WAIT`.
const PATIENT: Duration = Duration::from_secs(1);
const LAST_WAIT: Duration = Duration::from_secs(4);
/// Added to memories of any version, because older apps work with them too. The first two find what was said, in a
/// chat or in all, without reading the outputs of tools around it; the third measures long outputs without
/// reading them; the last finds a note that is saved again.
const INDEXES: [(&str, &str); 5] = [
    ("events_words", "events (session, ts) WHERE kind != 'tool'"),
    ("events_asked", "events (kind) WHERE kind != 'tool'"),
    (
        "events_long",
        "events (id, octet_length(body)) WHERE kind = 'tool' AND tool IS NOT 'SessionNote' AND octet_length(body) > 2000",
    ),
    // What one chat did last, and between which moments, without reading its outputs.
    ("events_steps", "events (session, kind, tool, ts)"),
    ("notes_same", "notes (kind, substr(text, 1, 80))"),
];
const MOMENT: &str = "memorie:moment:";
const ERROR_COLUMNS: &str =
    "id, fingerprint, message, path, line, command, first_ts, last_ts, seen, status, reopened";
/// Also leaves out programs the computer lacks, which older versions saved as errors of the project.
/// `digest` no longer records them.
const LIVE_ERROR: &str = "(NOT EXISTS
    (SELECT 1 FROM gone WHERE gone.path = errors.path AND gone.ts >= errors.last_ts)
    AND NOT (path IS NULL AND (message LIKE '%: command not found' OR message LIKE '%: command not found: %'
      OR message LIKE 'error: % is not installed for the toolchain%'
      OR message LIKE 'error: toolchain % is not installed%' OR message LIKE 'error: no such command: %')))";
/// Leaves out the notes written about files that are all gone now.
const LIVE_NOTE: &str = "(NOT EXISTS (SELECT 1 FROM note_files JOIN gone USING (path)
                WHERE note_id = notes.id AND gone.ts >= notes.ts)
      OR EXISTS (SELECT 1 FROM note_files WHERE note_id = notes.id AND path NOT IN (SELECT path FROM gone)))";
const FILE_COLUMNS: &str =
    "path, hash, size, mtime, tokens, summary, edits, last_author, last_change_ts, last_change";
const EVENT_COLUMNS: &str = "id, session, agent, ts, kind, tool, path, title, body";

pub struct Store {
    pub conn: Connection,
    pub root: PathBuf,
    /// Which folder was at `root` when this was opened.
    folder: Option<String>,
}

/// Unix time in milliseconds.
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

impl Store {
    /// Opens the memory of the project at `root`, creating it when missing.
    pub fn open(root: &Path) -> Result<Self> {
        let db = db_path(root)?;
        let data = data_dir()?;
        private_dir(&data)?;
        paths::make_private(&data.join("projects"))?;
        paths::make_private(&db)?;
        let real = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let is_settled = !db.exists() || place::make_way(&data, &db, &real)?;
        if !db.exists() {
            place::follow(&data, &db, &real)?;
        }
        let mut store = match Self::open_at(&db, root) {
            Err(error) if is_damaged(&error) => place::start_again(&db, root)?,
            store => store?,
        };
        if is_settled {
            place::remember(&db, &real);
        }
        store.folder = place::mark(&real);
        Ok(store)
    }

    pub fn open_at(db: &Path, root: &Path) -> Result<Self> {
        if let Some(dir) = db.parent() {
            paths::create_private_dir(dir)?;
        }
        // Created here so that it is private from the start; SQLite's side files copy its mode.
        // Closing it would drop the locks that another thread of this process already has on it.
        static CREATE: Mutex<()> = Mutex::new(());
        let alone = CREATE.lock();
        if !db.exists() {
            paths::private_file(
                fs::OpenOptions::new().create(true).truncate(false).write(true),
                db,
            )?;
        }
        drop(alone);
        let conn = Connection::open(db).with_context(|| format!("cannot open {}", db.display()))?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        // The last one gives back the room of a log that grew while something was reading.
        // These are the first to read, and the first read of a connection starts SQLite's shared index or waits for who
        // is starting it. When that one stands still for ten seconds, SQLite gives up with a locking protocol error,
        // whatever the busy timeout says. Nothing is wrong with the memory then, so it is asked again. While this
        // connection is open, nobody starts the index again.
        again(|| {
            Ok(conn.execute_batch(
                "PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL; PRAGMA journal_size_limit = 16777216;",
            )?)
        })?;
        conn.set_prepared_statement_cache_capacity(64);
        let store = Self {
            conn,
            root: fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf()),
            folder: None,
        };
        store.migrate().map_err(|error| {
            let place = if is_damaged(&error) {
                format!("the memory in {} is damaged; move it away to start a new one", db.display())
            } else {
                format!("cannot open the memory in {}", db.display())
            };
            error.context(place)
        })?;
        // Without them everything works, only slower, so a busy memory gets them another time.
        let _ = store.add_indexes();
        Ok(store)
    }

    fn add_indexes(&self) -> Result<()> {
        let names = INDEXES.map(|(name, _)| format!("'{name}'")).join(", ");
        let there: i64 =
            self.conn.query_row(&format!("SELECT COUNT(*) FROM sqlite_schema WHERE type = 'index' AND name IN ({names})"), [], |row| row.get(0))?;
        if there == INDEXES.len() as i64 {
            return Ok(());
        }
        self.atomic(|| {
            for (name, columns) in INDEXES {
                self.conn.execute_batch(&format!("CREATE INDEX IF NOT EXISTS {name} ON {columns}"))?;
            }
            Ok(())
        })
    }

    fn version(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?)
    }

    fn migrate(&self) -> Result<()> {
        let version = self.version()?;
        ensure!(
            version <= SCHEMA_VERSION,
            "this memory was made by a newer version of Memorie; update Memorie to open it"
        );
        if version == SCHEMA_VERSION {
            return Ok(());
        }
        self.enable_wal()?;
        self.atomic(|| {
            // Another process may have done part of this while this one waited for the lock.
            let version = self.version()?;
            if version < 1 {
                self.conn.execute_batch(include_str!("schema.sql"))?;
            }
            if version < 2 {
                self.conn.execute_batch(include_str!("map.sql"))?;
            }
            if version < 3 {
                self.conn.execute_batch(include_str!("live.sql"))?;
            }
            if version < SCHEMA_VERSION {
                self.conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            }
            Ok(())
        })
    }

    /// SQLite does not wait for the lock when it changes the journal mode, so this retries.
    fn enable_wal(&self) -> Result<()> {
        let mut attempts = 0;
        loop {
            let mode = self
                .conn
                .query_row("PRAGMA journal_mode = WAL", [], |row| {
                    row.get::<_, String>(0)
                });
            match mode {
                Ok(_) => return Ok(()),
                Err(error) if attempts < 100 && is_busy(&error) => {
                    attempts += 1;
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => return Err(error).context("cannot prepare the memory file"),
            }
        }
    }

    /// Runs `work` in one write transaction, or as part of the one already open.
    pub fn atomic<T>(&self, work: impl FnOnce() -> Result<T>) -> Result<T> {
        if !self.conn.is_autocommit() {
            return work();
        }
        let run = || {
            let tx = self.begin()?;
            let value = work()?;
            tx.commit()?;
            Ok(value)
        };
        run().map_err(explain)
    }

    /// Whether another folder is at the project's path since this was opened. It may be another project, so
    /// nothing more is saved here: open the memory again.
    pub fn is_replaced(&self) -> bool {
        self.folder.is_some() && place::mark(&self.root).is_some_and(|now| Some(now) != self.folder)
    }

    /// SQLite looks for the lock ever more rarely while it waits, so with many processes writing the unlucky
    /// ones gave up and lost what they had to save. Those look often until they get it.
    fn begin(&self) -> Result<rusqlite::Transaction<'_>> {
        ensure!(!self.is_replaced(), "another folder is now at {}; nothing was saved, try again", self.root.display());
        let start = || {
            rusqlite::Transaction::new_unchecked(&self.conn, rusqlite::TransactionBehavior::Immediate)
        };
        let error = match start() {
            Err(error) if is_busy(&error) => error,
            begun => return Ok(begun?),
        };
        let waited: i64 = self.conn.query_row("PRAGMA busy_timeout", [], |row| row.get(0))?;
        let waited = Duration::from_millis(waited.max(0) as u64);
        if waited < PATIENT {
            return Err(error.into());
        }
        self.conn.busy_timeout(Duration::ZERO)?;
        let until = Instant::now() + LAST_WAIT;
        let begun = loop {
            std::thread::sleep(Duration::from_millis(3));
            match start() {
                Err(error) if is_busy(&error) && Instant::now() < until => {}
                begun => break begun,
            }
        };
        self.conn.busy_timeout(waited)?;
        Ok(begun?)
    }

    /// `path` relative to the root with '/', or `None` when it is outside the project. Links are
    /// followed, so one that leads out of the project does not count as part of it.
    /// A name that is not one plain line does not count either.
    pub fn rel_path(&self, path: &Path) -> Option<String> {
        self.inside(path).filter(|path| is_plain_path(path))
    }

    fn inside(&self, path: &Path) -> Option<String> {
        let written = self.written_path(path)?;
        let full = self.root.join(&written);
        let known = full
            .ancestors()
            .take_while(|dir| dir.starts_with(&self.root))
            .find(|dir| dir.exists());
        let Some(known) = known else { return Some(written) };
        let real = fs::canonicalize(known).ok()?;
        if real == known {
            return Some(written);
        }
        self.written_path(&real.join(full.strip_prefix(known).ok()?))
    }

    fn written_path(&self, path: &Path) -> Option<String> {
        let relative = if path.is_absolute() {
            match path.strip_prefix(&self.root) {
                Ok(relative) => relative.to_path_buf(),
                Err(_) => {
                    let known = path.ancestors().find(|dir| dir.exists())?;
                    fs::canonicalize(known)
                        .ok()?
                        .join(path.strip_prefix(known).ok()?)
                        .strip_prefix(&self.root)
                        .ok()?
                        .to_path_buf()
                }
            }
        } else {
            path.to_path_buf()
        };
        let mut parts: Vec<String> = Vec::new();
        for part in relative.components() {
            match part {
                Component::Normal(name) => parts.push(name.to_string_lossy().into_owned()),
                Component::CurDir => {}
                Component::ParentDir => {
                    parts.pop()?;
                }
                Component::RootDir | Component::Prefix(_) => return None,
            }
        }
        (!parts.is_empty()).then(|| parts.join("/"))
    }

    // Notes

    /// Saves a note and makes it searchable. A current note with the same kind and text is reused.
    /// Callers redact secrets first.
    pub fn add_note(&self, note: &NewNote) -> Result<i64> {
        let text = note.text.trim();
        ensure!(!text.is_empty(), "the note is empty");
        // The window labels findings "Fact", and agents write that word too. After a repair they write "fix".
        let kind = if matches!(note.kind.as_str(), "fact" | "fix") { "finding" } else { note.kind.as_str() };
        if !["decision", "finding", "failed_attempt", "todo"].contains(&kind) {
            bail!(
                "unknown note kind '{}' (use decision, finding, failed_attempt or todo)",
                kind
            );
        }
        self.atomic(|| {
            let same: Option<i64> = self
                .conn
                .prepare_cached(
                    "SELECT id FROM notes WHERE kind = ?1 AND substr(text, 1, 80) = substr(?2, 1, 80)
                       AND text = ?2 AND +status = 'current'",
                )?
                .query_row(params![kind, text], |row| row.get(0))
                .optional()?;
            let id = match same {
                Some(id) => {
                    // Saying it again may bring the reason that was missing.
                    self.conn.execute(
                        "UPDATE notes SET why = COALESCE(why, ?2), evidence = COALESCE(evidence, ?3) WHERE id = ?1",
                        params![id, note.why, note.evidence],
                    )?;
                    id
                }
                None => {
                    let keywords = note.keywords.join(", ");
                    self.conn.execute(
                        "INSERT INTO notes (kind, text, why, keywords, evidence, author, session, ts)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                        params![
                            kind,
                            text,
                            note.why,
                            keywords,
                            note.evidence,
                            note.author,
                            note.session,
                            now()
                        ],
                    )?;
                    self.conn.last_insert_rowid()
                }
            };
            for path in &note.files {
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
        })
    }

    /// Notes with `status`, or all of them, newest first.
    pub fn notes(&self, status: Option<&str>) -> Result<Vec<Note>> {
        self.query_notes("?1 IS NULL OR status = ?1", params![status])
    }

    pub fn note(&self, id: i64) -> Result<Option<Note>> {
        Ok(self.query_notes("id = ?1", params![id])?.pop())
    }

    pub fn notes_for_path(&self, path: &str) -> Result<Vec<Note>> {
        self.query_notes(
            "status != 'superseded' AND id IN (SELECT note_id FROM note_files WHERE path = ?1)",
            params![path],
        )
    }

    fn query_notes(&self, filter: &str, args: impl rusqlite::Params) -> Result<Vec<Note>> {
        let mut query = self.conn.prepare_cached(&format!(
            "SELECT id, kind, text, why, keywords, evidence, author, session, ts, status, verified
             FROM notes WHERE ({filter}) AND {LIVE_NOTE} ORDER BY ts DESC, id DESC"
        ))?;
        let mut notes = query
            .query_map(args, |row| {
                Ok(Note {
                    id: row.get(0)?,
                    kind: row.get(1)?,
                    text: row.get(2)?,
                    why: row.get(3)?,
                    keywords: row
                        .get::<_, String>(4)?
                        .split(", ")
                        .filter(|word| !word.is_empty())
                        .map(str::to_owned)
                        .collect(),
                    evidence: row.get(5)?,
                    author: row.get(6)?,
                    session: row.get(7)?,
                    ts: row.get(8)?,
                    status: row.get(9)?,
                    verified: row.get(10)?,
                    files: Vec::new(),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut files = self
            .conn
            .prepare_cached("SELECT path, hash FROM note_files
                 WHERE note_id = ?1 AND path NOT IN (SELECT path FROM gone) ORDER BY path")?;
        for note in &mut notes {
            note.files = files
                .query_map([note.id], |row| {
                    Ok(NoteFile {
                        path: row.get(0)?,
                        hash: row.get(1)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?;
        }
        Ok(notes)
    }

    /// Sets current, stale or superseded. Returns false when the note does not exist.
    pub fn note_set_status(&self, id: i64, status: &str) -> Result<bool> {
        Ok(self
            .conn
            .execute("UPDATE notes SET status = ?2 WHERE id = ?1", params![id, status])?
            > 0)
    }

    pub fn note_set_verified(&self, id: i64, verified: bool) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE notes SET verified = ?2 WHERE id = ?1",
            params![id, verified],
        )? > 0)
    }

    // Sessions and events

    pub fn touch_session(&self, id: &str, agent: &str) -> Result<()> {
        self.atomic(|| {
            self.conn
                .prepare_cached(
                    "INSERT INTO sessions (id, agent, started, last_seen) VALUES (?1, ?2, ?3, ?3)
                     ON CONFLICT (id) DO UPDATE SET last_seen = excluded.last_seen",
                )?
                .execute(params![id, agent, now()])?;
            Ok(())
        })
    }

    /// Most recently used first.
    pub fn sessions(&self) -> Result<Vec<Session>> {
        self.rows(
            "SELECT id, agent, started, last_seen FROM sessions ORDER BY last_seen DESC",
            [],
            |row| {
                Ok(Session {
                    id: row.get(0)?,
                    agent: row.get(1)?,
                    started: row.get(2)?,
                    last_seen: row.get(3)?,
                })
            },
        )
    }

    /// When an agent last used this memory, through its hooks or the MCP server, and which one.
    /// Nothing the app does by itself counts.
    pub fn last_use(&self) -> Result<Option<(i64, String)>> {
        Ok(self
            .conn
            .query_row(
                "SELECT last_seen, agent FROM sessions
                 UNION ALL SELECT ts, SUBSTR(session, 5) FROM usage WHERE session LIKE 'mcp:_%'
                 ORDER BY 1 DESC LIMIT 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    /// Keeps the original text and makes prompts and replies searchable. Callers redact first. The
    /// content of files made to hold secrets is never kept, because redaction can miss some.
    pub fn add_event(&self, event: &NewEvent) -> Result<i64> {
        let body = match &event.path {
            Some(path) if holds_secrets(path) => "[not kept: this file may hold secrets]",
            _ => event.body.as_str(),
        };
        self.atomic(|| {
            self.conn
                .prepare_cached(
                    "INSERT INTO events (session, agent, ts, kind, tool, path, title, body)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                )?
                .execute(params![
                    event.session,
                    event.agent,
                    now(),
                    event.kind,
                    event.tool,
                    event.path,
                    event.title,
                    body
                ])?;
            let id = self.conn.last_insert_rowid();
            if event.kind != "tool" {
                self.index_chunk(
                    "chat",
                    &id.to_string(),
                    event.path.as_deref(),
                    &event.title,
                    None,
                    body,
                )?;
            }
            if id % TRIM_EVERY == 0 {
                self.trim_outputs(TOOL_BYTES, TRIM_BATCH)?;
            }
            Ok(id)
        })
    }

    /// The same look at the room as the one that saving does now and then. Returns how many outputs were emptied.
    pub fn trim_old_outputs(&self) -> Result<usize> {
        self.atomic(|| self.trim_outputs(TOOL_BYTES, TRIM_BATCH))
    }

    /// Empties the oldest long tool outputs (shorter ones, as the index says, are always kept), at most `batch`, until the rest fits in `room` bytes. Prompts, replies and
    /// the list of what was done all stay.
    fn trim_outputs(&self, room: i64, batch: i64) -> Result<usize> {
        Ok(self.conn.execute(
            "UPDATE events SET body = '[not kept: this output was old and long]' WHERE id IN
               (SELECT id FROM (SELECT id, SUM(octet_length(body)) OVER (ORDER BY id DESC) AS used FROM events
                                WHERE kind = 'tool' AND tool IS NOT 'SessionNote' AND octet_length(body) > 2000)
                WHERE used > ?1 ORDER BY id LIMIT ?2)",
            [room, batch],
        )?)
    }

    pub fn event(&self, id: i64) -> Result<Option<Event>> {
        Ok(self
            .rows(
                &format!("SELECT {EVENT_COLUMNS} FROM events WHERE id = ?1"),
                [id],
                read_event,
            )?
            .pop())
    }

    /// Everything said in a chat, oldest first.
    pub fn words(&self, session: &str) -> Result<Vec<Words>> {
        self.rows(
            "SELECT id, session, agent, ts, kind = 'prompt', body FROM events
             WHERE session = ?1 AND kind != 'tool' ORDER BY ts, id",
            [session],
            |row| {
                Ok(Words {
                    event: row.get(0)?,
                    session: row.get(1)?,
                    agent: row.get(2)?,
                    ts: row.get(3)?,
                    by_person: row.get(4)?,
                    text: row.get(5)?,
                })
            },
        )
    }

    /// The chats where something was said, the latest first.
    pub fn talks(&self, limit: usize) -> Result<Vec<Talk>> {
        self.rows(
            "SELECT session, MAX(ts), COUNT(*) FROM events WHERE kind != 'tool'
             GROUP BY session ORDER BY 2 DESC LIMIT ?1",
            [limit as i64],
            |row| Ok(Talk { session: row.get(0)?, last_ts: row.get(1)?, words: row.get(2)? }),
        )
    }

    /// The last `limit` events of a session, or of the whole project, newest first. Leaves out the edits of
    /// files that have left since.
    pub fn recent_events(&self, session: Option<&str>, limit: usize) -> Result<Vec<Event>> {
        // A chat with few events must not make this read those of all the others.
        let of_chat = if session.is_some() { "session = ?1" } else { "?1 IS NULL" };
        self.rows(
            &format!(
                "SELECT {EVENT_COLUMNS} FROM events
                 WHERE {of_chat} AND NOT EXISTS
                   (SELECT 1 FROM gone WHERE gone.path = events.path AND gone.ts >= events.ts)
                 ORDER BY id DESC LIMIT ?2"
            ),
            params![session, limit as i64],
            read_event,
        )
    }

    /// Records that an agent changed `path`; `change` is a short description when known.
    pub fn record_edit(
        &self,
        session: &str,
        agent: &str,
        path: &str,
        change: Option<&str>,
    ) -> Result<()> {
        let ts = now();
        self.atomic(|| {
            self.conn
                .prepare_cached(
                    "INSERT INTO edits (session, agent, path, ts) VALUES (?1, ?2, ?3, ?4)",
                )?
                .execute(params![session, agent, path, ts])?;
            self.conn
                .prepare_cached(
                    "INSERT INTO files (path, edits, last_author, last_change_ts, last_change)
                     VALUES (?1, 1, ?2, ?3, ?4)
                     ON CONFLICT (path) DO UPDATE SET edits = edits + 1,
                       last_author = excluded.last_author,
                       last_change_ts = excluded.last_change_ts,
                       last_change = excluded.last_change",
                )?
                .execute(params![path, agent, ts, change])?;
            Ok(())
        })
    }

    // Checks and errors

    pub fn add_run(&self, session: &str, command: &str, ok: Option<bool>) -> Result<i64> {
        self.conn
            .prepare_cached("INSERT INTO runs (session, command, ok, ts) VALUES (?1, ?2, ?3, ?4)")?
            .execute(params![session, command, ok, now()])?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Inserts the error or updates the one with the same fingerprint, reopening it if closed.
    pub fn record_error(&self, error: &NewError) -> Result<(ErrorRow, ErrorChange)> {
        self.atomic(|| {
            let before: Option<String> = self
                .conn
                .prepare_cached("SELECT status FROM errors WHERE fingerprint = ?1")?
                .query_row([&error.fingerprint], |row| row.get(0))
                .optional()?;
            self.conn
                .prepare_cached(
                    "INSERT INTO errors (fingerprint, message, path, line, command, first_ts, last_ts)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
                     ON CONFLICT (fingerprint) DO UPDATE SET message = excluded.message,
                       path = excluded.path, line = excluded.line, command = excluded.command,
                       last_ts = excluded.last_ts, seen = seen + 1,
                       reopened = reopened + (status = 'closed'), status = 'open'",
                )?
                .execute(params![
                    error.fingerprint,
                    error.message,
                    error.path,
                    error.line,
                    error.command,
                    now()
                ])?;
            let row = self
                .rows(
                    &format!("SELECT {ERROR_COLUMNS} FROM errors WHERE fingerprint = ?1"),
                    [&error.fingerprint],
                    read_error,
                )?
                .pop()
                .context("the error was not saved")?;
            self.index_error(row.id)?;
            let change = match before.as_deref() {
                None => ErrorChange::New,
                Some("closed") => ErrorChange::Reopened,
                Some(_) => ErrorChange::StillOpen,
            };
            Ok((row, change))
        })
    }

    pub(crate) fn index_error(&self, id: i64) -> Result<()> {
        let found = self
            .rows(&format!("SELECT {ERROR_COLUMNS} FROM errors WHERE id = ?1"), [id], read_error)?
            .pop();
        let Some(error) = found else { return Ok(()) };
        let reference = id.to_string();
        self.drop_chunks("error", &reference)?;
        let path = error.path.as_deref();
        self.index_chunk("error", &reference, path, &error.command, error.line, &error.message)?;
        Ok(())
    }

    pub fn close_error(&self, id: i64) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE errors SET status = 'closed' WHERE id = ?1 AND status = 'open'",
            [id],
        )? > 0)
    }

    /// Brings an open error of another memory with its history. `None` when this memory already has it, which then
    /// only learns that it is older.
    pub fn adopt_error(&self, error: &ErrorRow) -> Result<Option<i64>> {
        self.atomic(|| {
            let added = self.conn.execute(
                "INSERT OR IGNORE INTO errors
                   (fingerprint, message, path, line, command, first_ts, last_ts, seen, reopened)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    error.fingerprint,
                    error.message,
                    error.path,
                    error.line,
                    error.command,
                    error.first_ts,
                    error.last_ts,
                    error.seen,
                    error.reopened
                ],
            )?;
            if added == 0 {
                self.conn.execute(
                    "UPDATE errors SET first_ts = min(first_ts, ?2) WHERE fingerprint = ?1",
                    params![error.fingerprint, error.first_ts],
                )?;
                return Ok(None);
            }
            let id = self.conn.last_insert_rowid();
            self.index_error(id)?;
            Ok(Some(id))
        })
    }

    /// Undoes a close made by hand. The failure did not come back, so it does not count as such.
    pub fn reopen_error(&self, id: i64) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE errors SET status = 'open' WHERE id = ?1 AND status = 'closed'",
            [id],
        )? > 0)
    }

    /// Whether an error still says something about the project.
    pub fn is_live_error(&self, id: i64) -> Result<bool> {
        Ok(self
            .conn
            .prepare_cached(&format!("SELECT 1 FROM errors WHERE id = ?1 AND {LIVE_ERROR}"))?
            .exists([id])?)
    }

    pub fn open_errors(&self) -> Result<Vec<ErrorRow>> {
        self.errors(Some("open"))
    }

    /// Errors with `status`, or all of them, latest first. Those of a file that has left since are hidden.
    pub fn errors(&self, status: Option<&str>) -> Result<Vec<ErrorRow>> {
        self.rows(
            &format!(
                "SELECT {ERROR_COLUMNS} FROM errors
                 WHERE (?1 IS NULL OR status = ?1) AND {LIVE_ERROR} ORDER BY last_ts DESC, id DESC"
            ),
            [status],
            read_error,
        )
    }

    // Files, links and the search index

    pub fn files(&self) -> Result<Vec<FileRow>> {
        self.rows(
            &format!("SELECT {FILE_COLUMNS} FROM files ORDER BY path"),
            [],
            read_file,
        )
    }

    pub fn file(&self, path: &str) -> Result<Option<FileRow>> {
        Ok(self
            .rows(
                &format!("SELECT {FILE_COLUMNS} FROM files WHERE path = ?1"),
                [path],
                read_file,
            )?
            .pop())
    }

    /// Saves what the scan knows about a file and leaves its edit history as it is.
    pub fn upsert_file(&self, file: &FileRow) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO files (path, hash, size, mtime, tokens, summary)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT (path) DO UPDATE SET hash = excluded.hash, size = excluded.size,
                   mtime = excluded.mtime, tokens = excluded.tokens, summary = excluded.summary",
            )?
            .execute(params![
                file.path,
                file.hash,
                file.size,
                file.mtime,
                file.tokens,
                file.summary
            ])?;
        Ok(())
    }

    /// Forgets a file that no longer exists, with its chunks and outgoing links.
    pub fn remove_file(&self, path: &str) -> Result<()> {
        self.atomic(|| {
            self.drop_chunks("file", path)?;
            self.conn.execute("DELETE FROM links WHERE src = ?1", [path])?;
            self.conn.execute("DELETE FROM files WHERE path = ?1", [path])?;
            Ok(())
        })
    }

    pub fn links(&self) -> Result<Vec<(String, String)>> {
        self.rows("SELECT src, dst FROM links ORDER BY src, dst", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
    }

    /// Replaces the outgoing links of `src`.
    pub fn set_links(&self, src: &str, targets: &[String]) -> Result<()> {
        self.atomic(|| {
            self.conn
                .prepare_cached("DELETE FROM links WHERE src = ?1")?
                .execute([src])?;
            let mut insert = self
                .conn
                .prepare_cached("INSERT OR IGNORE INTO links (src, dst) VALUES (?1, ?2)")?;
            for dst in targets {
                insert.execute([src, dst])?;
            }
            Ok(())
        })
    }

    /// Skips the purpose of a file or folder that has left the project.
    pub fn index_chunk(
        &self,
        kind: &str,
        reference: &str,
        path: Option<&str>,
        title: &str,
        line: Option<i64>,
        body: &str,
    ) -> Result<()> {
        self.atomic(|| {
            if kind == "file" && line.is_none() && self.has_left(reference)? {
                return Ok(());
            }
            self.conn
                .prepare_cached(
                    "INSERT INTO chunks (kind, ref, path, title, line_start, body)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )?
                .execute(params![kind, reference, path, title, line, body])?;
            let id = self.conn.last_insert_rowid();
            self.conn
                .prepare_cached(
                    "INSERT INTO chunks_fts (rowid, title, path_terms, body) VALUES (?1, ?2, ?3, ?4)",
                )?
                .execute(params![id, title, path.map(path_terms).unwrap_or_default(), body])?;
            Ok(())
        })
    }

    pub fn drop_chunks(&self, kind: &str, reference: &str) -> Result<()> {
        self.atomic(|| {
            self.conn
                .prepare_cached(
                    "DELETE FROM chunks_fts WHERE rowid IN
                       (SELECT id FROM chunks WHERE kind = ?1 AND ref = ?2)",
                )?
                .execute([kind, reference])?;
            self.conn
                .prepare_cached("DELETE FROM chunks WHERE kind = ?1 AND ref = ?2")?
                .execute([kind, reference])?;
            Ok(())
        })
    }

    // What each chat already received

    /// Returns true the first time `item` is marked for this chat.
    pub fn mark_sent(&self, session: &str, item: &str) -> Result<bool> {
        self.atomic(|| {
            let mut mark =
                self.conn.prepare_cached("INSERT OR IGNORE INTO sent (session, item) VALUES (?1, ?2)")?;
            Ok(mark.execute([session, item])? > 0)
        })
    }

    pub fn was_sent(&self, session: &str, item: &str) -> Result<bool> {
        Ok(self
            .conn
            .prepare_cached("SELECT 1 FROM sent WHERE session = ?1 AND item = ?2")?
            .exists([session, item])?)
    }

    /// Call it when the chat lost its history (clear or compact).
    pub fn clear_sent(&self, session: &str) -> Result<()> {
        self.atomic(|| {
            self.conn.execute("DELETE FROM sent WHERE session = ?1", [session])?;
            Ok(())
        })
    }

    /// Returns true only the first time it is called for a turn.
    pub fn pass_gate(&self, session: &str, turn: &str) -> Result<bool> {
        Ok(self
            .conn
            .prepare_cached("INSERT OR IGNORE INTO gates (session, turn) VALUES (?1, ?2)")?
            .execute([session, turn])?
            > 0)
    }

    /// Whether this process is the first to handle a moment of a chat. `moment` holds what makes it
    /// different from others; the same one counts again after a few seconds.
    pub fn claim_moment(&self, session: &str, moment: &str) -> Result<bool> {
        const TOGETHER_MS: i64 = 3_000;
        let mark = format!("{MOMENT}{}:", &blake3::hash(moment.as_bytes()).to_hex()[..24]);
        self.atomic(|| {
            let now = now();
            // Only the last seconds are kept, so the table does not grow.
            self.conn
                .prepare_cached(
                    "DELETE FROM gates WHERE session = ?1 AND turn >= ?2 AND turn < ?2 || 'z'
                     AND CAST(substr(turn, ?3) AS INTEGER) < ?4",
                )?
                .execute(params![session, MOMENT, mark.len() as i64 + 1, now - TOGETHER_MS])?;
            let seen: bool = self
                .conn
                .prepare_cached(
                    "SELECT EXISTS (SELECT 1 FROM gates WHERE session = ?1 AND turn >= ?2 AND turn < ?2 || 'z')",
                )?
                .query_row([session, &mark], |row| row.get(0))?;
            Ok(!seen && self.pass_gate(session, &format!("{mark}{now}"))?)
        })
    }

    pub fn add_usage(
        &self,
        session: &str,
        kind: &str,
        chars_in: usize,
        chars_out: usize,
    ) -> Result<()> {
        self.atomic(|| {
            self.conn
                .prepare_cached(
                    "INSERT INTO usage (ts, session, kind, chars_in, chars_out)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )?
                .execute(params![now(), session, kind, chars_in as i64, chars_out as i64])?;
            Ok(())
        })
    }

    pub fn stats(&self) -> Result<Stats> {
        Ok(self.conn.query_row(
            &format!("SELECT (SELECT COUNT(*) FROM files),
                    (SELECT COALESCE(SUM(tokens), 0) FROM files),
                    (SELECT COUNT(*) FROM links),
                    (SELECT COUNT(*) FROM notes WHERE status = 'current' AND {LIVE_NOTE}),
                    (SELECT COUNT(*) FROM notes WHERE status = 'stale' AND {LIVE_NOTE}),
                    (SELECT COUNT(*) FROM errors WHERE status = 'open' AND {LIVE_ERROR}),
                    (SELECT COUNT(*) FROM errors WHERE status = 'closed' AND {LIVE_ERROR}),
                    (SELECT COUNT(*) FROM sessions),
                    (SELECT COUNT(*) FROM events),
                    (SELECT COALESCE(SUM(chars_in), 0) FROM usage),
                    (SELECT COALESCE(SUM(chars_out), 0) FROM usage)"),
            [],
            |row| {
                Ok(Stats {
                    files: row.get(0)?,
                    tokens: row.get(1)?,
                    links: row.get(2)?,
                    notes: row.get(3)?,
                    stale_notes: row.get(4)?,
                    open_errors: row.get(5)?,
                    closed_errors: row.get(6)?,
                    sessions: row.get(7)?,
                    events: row.get(8)?,
                    chars_in: row.get(9)?,
                    chars_out: row.get(10)?,
                })
            },
        )?)
    }

    fn rows<T>(
        &self,
        sql: &str,
        args: impl rusqlite::Params,
        read: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>> {
        Ok(self
            .conn
            .prepare_cached(sql)?
            .query_map(args, read)?
            .collect::<rusqlite::Result<_>>()?)
    }
}

/// Each try already lasts as long as SQLite itself waits, so there are few.
const TRIES: usize = 3;

/// Repeats only what SQLite answers with a locking protocol error. Anything else comes back at once.
fn again<T>(mut work: impl FnMut() -> Result<T>) -> Result<T> {
    let mut tries = 1;
    loop {
        match work() {
            Err(error) if tries < TRIES && code(&error) == Some(ErrorCode::FileLockingProtocolFailed) => tries += 1,
            done => return done,
        }
    }
}

fn code(error: &anyhow::Error) -> Option<ErrorCode> {
    error.downcast_ref::<rusqlite::Error>()?.sqlite_error_code()
}

fn is_damaged(error: &anyhow::Error) -> bool {
    matches!(code(error), Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt))
}

/// The last one is many processes opening the memory in the same moment.
fn is_wait(code: ErrorCode) -> bool {
    matches!(code, ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked | ErrorCode::FileLockingProtocolFailed)
}

fn is_busy(error: &rusqlite::Error) -> bool {
    error.sqlite_error_code().is_some_and(is_wait)
}

/// Says in plain words what the person can solve.
fn explain(error: anyhow::Error) -> anyhow::Error {
    match code(&error) {
        Some(ErrorCode::DiskFull) => error.context("the disk is full, so the memory was not saved"),
        Some(code) if is_wait(code) => {
            error.context("another process is using this memory; try again in a moment")
        }
        Some(ErrorCode::ReadOnly) => error.context("the memory cannot be written; check the permissions of its folder"),
        _ => error,
    }
}

/// The path plus its camelCase words apart, so 'invoiceTable' is found by 'table'.
/// Punctuation needs no work: the tokenizer already splits on it.
fn path_terms(path: &str) -> String {
    let mut words = String::with_capacity(path.len() * 2);
    let mut previous_lower = false;
    for letter in path.chars() {
        if letter.is_uppercase() && previous_lower {
            words.push(' ');
        }
        previous_lower = letter.is_lowercase() || letter.is_numeric();
        words.push(letter);
    }
    if words.len() == path.len() {
        words
    } else {
        format!("{path} {words}")
    }
}

fn read_error(row: &Row<'_>) -> rusqlite::Result<ErrorRow> {
    Ok(ErrorRow {
        id: row.get(0)?,
        fingerprint: row.get(1)?,
        message: row.get(2)?,
        path: row.get(3)?,
        line: row.get(4)?,
        command: row.get(5)?,
        first_ts: row.get(6)?,
        last_ts: row.get(7)?,
        seen: row.get(8)?,
        status: row.get(9)?,
        reopened: row.get(10)?,
    })
}

fn read_file(row: &Row<'_>) -> rusqlite::Result<FileRow> {
    Ok(FileRow {
        path: row.get(0)?,
        hash: row.get(1)?,
        size: row.get(2)?,
        mtime: row.get(3)?,
        tokens: row.get(4)?,
        summary: row.get(5)?,
        edits: row.get(6)?,
        last_author: row.get(7)?,
        last_change_ts: row.get(8)?,
        last_change: row.get(9)?,
    })
}

fn read_event(row: &Row<'_>) -> rusqlite::Result<Event> {
    Ok(Event {
        id: row.get(0)?,
        session: row.get(1)?,
        agent: row.get(2)?,
        ts: row.get(3)?,
        kind: row.get(4)?,
        tool: row.get(5)?,
        path: row.get(6)?,
        title: row.get(7)?,
        body: row.get(8)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_locking_protocol_error_is_tried_again_and_not_forever() {
        let failure = |code| anyhow::Error::from(rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(code), None));
        for (code, failures, tries, is_done) in [
            (rusqlite::ffi::SQLITE_PROTOCOL, 1, 2, true),
            (rusqlite::ffi::SQLITE_PROTOCOL, 9, TRIES, false),
            (rusqlite::ffi::SQLITE_BUSY, 1, 1, false),
            (rusqlite::ffi::SQLITE_CORRUPT, 1, 1, false),
        ] {
            let mut tried = 0;
            let done = again(|| {
                tried += 1;
                if tried > failures { Ok(()) } else { Err(failure(code)) }
            });
            assert_eq!((tried, done.is_ok()), (tries, is_done), "{code}");
        }
    }

    #[test]
    fn old_long_outputs_make_room_and_the_rest_stays() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_at(&dir.path().join("memory.db"), dir.path()).unwrap();
        let add = |kind: &str, body: String| {
            let event = NewEvent { kind: kind.into(), title: "t".into(), body, ..NewEvent::default() };
            store.add_event(&event).unwrap()
        };
        let long = "x".repeat(3_000);
        let (prompt, short) = (add("prompt", long.clone()), add("tool", "ok".into()));
        let outputs: Vec<i64> = (0..4).map(|_| add("tool", long.clone())).collect();
        let size = |id: i64| store.event(id).unwrap().unwrap().body.len();
        assert_eq!(store.trim_outputs(7_000, 1).unwrap(), 1);
        assert!(size(outputs[0]) < 100 && size(outputs[1]) == 3_000);
        assert_eq!(store.trim_outputs(7_000, 9).unwrap(), 1);
        assert_eq!(store.trim_outputs(7_000, 9).unwrap(), 0);
        assert!(size(outputs[0]) < 100 && size(outputs[1]) < 100);
        assert_eq!((size(outputs[2]), size(outputs[3]), size(prompt), size(short)), (3_000, 3_000, 3_000, 2));
    }
}
