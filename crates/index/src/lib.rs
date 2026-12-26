//! Incremental scan of project files into chunks and links.

mod about;
mod links;
mod manifest;
mod mask;
mod meaning;
mod names;
mod select;
pub use select::sizes;
mod text;
mod tracked;

use anyhow::Result;
use links::Paths;
use names::Names;
use rusqlite::{ErrorCode, params};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    io::Read,
    iter,
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};
use store::{FileRow, Move, Store};

const BATCH: usize = 64;
const MAX_WORKERS: usize = 8;
/// Above this many new files at once, unchanged files are checked for references to them later, all together.
const MAX_RELINKED: usize = 32;
/// A sync with less time than this leaves that check for the next one.
const RELINK_BUDGET: Duration = Duration::from_secs(2);
/// The coarsest file times in use: some disks only keep them every two seconds.
const CLOCK_TICK_MS: u64 = 2000;
/// Where the memory keeps that the check is pending.
const RELINK_KEY: (&str, &str) = ("memorie-index", "relink");
/// The rules that found the links in the memory. Change the number when `links` finds others: files that
/// did not change are then read again once.
const RULES_KEY: (&str, &str) = ("memorie-index-rules", "3");

#[derive(Debug, Clone, Default, Serialize)]
pub struct SyncReport {
    pub scanned: usize,
    pub updated: usize,
    /// How many of the memory's files are no longer on disk, or no longer belong in it.
    pub removed: usize,
    /// Files that left the disk, without those that moved.
    pub removed_paths: Vec<String>,
    /// Files that came back, with what was known about them.
    pub restored: Vec<String>,
    pub moved: Vec<Move>,
    /// False when the time budget ran out before the whole project was visited.
    pub complete: bool,
    /// Unchanged files may still lack links to new ones. A sync with more time adds them.
    pub links_pending: bool,
    /// Links or notes about files that did not change were brought up to date.
    pub settled: bool,
}

impl SyncReport {
    pub fn changed(&self) -> bool {
        self.updated + self.removed > 0 || self.settled
    }

    /// Finishes what needs the whole list of changes, and leaves the notice for the person.
    fn settle(&mut self, store: &Store) -> Result<()> {
        self.removed_paths.retain(|path| !self.moved.iter().any(|step| step.from == *path));
        self.removed_paths.sort();
        self.restored.sort();
        self.moved.sort_by(|a, b| a.to.cmp(&b.to));
        store.atomic(|| {
            store.folders_moved(&self.moved)?;
            store.add_notice(&self.removed_paths, &self.moved, &self.restored)
        })
    }
}

enum Saved {
    Same,
    Updated,
    Restored,
    MovedFrom(String),
}

struct Known {
    hash: String,
    size: i64,
    mtime: i64,
}

struct Found {
    path: String,
    size: i64,
    mtime: i64,
    /// When the file was listed, always before its text is read.
    listed: i64,
}

impl Found {
    /// The time to store. Two versions of the same size written within one tick of the clock look
    /// alike, so a file read this soon after its last change may still be the older one. It gets a time
    /// that does not match, and the next scan reads it again.
    fn mtime_to_store(&self) -> i64 {
        self.mtime - i64::from(self.listed.abs_diff(self.mtime) < CLOCK_TICK_MS)
    }
}

enum Content {
    /// Same text as before, only touched. Holds its hash.
    Same(String),
    /// No longer readable as text, or gone.
    Unusable,
    Text(Box<Indexed>),
}

struct Indexed {
    row: FileRow,
    chunks: Vec<Prepared>,
    links: Vec<String>,
    about: about::About,
}

struct Prepared {
    chunk: text::Chunk,
    title_terms: String,
    body_terms: String,
}

/// Brings the memory up to date with the files on disk. Stops when `budget` runs out; the next call
/// carries on with what is left.
pub fn sync(store: &Store, budget: Duration) -> Result<SyncReport> {
    let deadline = Instant::now() + budget;
    let waited: i64 = store.conn.query_row("PRAGMA busy_timeout", [], |row| row.get(0))?;
    store.conn.busy_timeout(budget.min(Duration::from_millis(waited.max(0) as u64)))?;
    let mut report = SyncReport::default();
    let result = sync_until(store, budget, deadline, &mut report);
    // The notice goes first: reading the links of a whole project again can take a while.
    let result = report.settle(store).and(result).and_then(|files| match files {
        Some(files) => relink_pending(store, files, budget, &mut report),
        None => Ok(()),
    });
    let result = result.and_then(|()| meaning::settle(store, deadline)).map(|settled| report.settled |= settled);
    store.conn.busy_timeout(Duration::from_millis(waited.max(0) as u64))?;
    match result {
        Ok(()) => Ok(report),
        // Another process is writing; the next call will find whatever is still missing.
        Err(error) if is_busy(&error) => {
            report.complete = false;
            Ok(report)
        }
        Err(error) => Err(error),
    }
}

/// Returns the files of the project when all of them were visited, and nothing otherwise.
fn sync_until(
    store: &Store,
    budget: Duration,
    deadline: Instant,
    report: &mut SyncReport,
) -> Result<Option<HashSet<String>>> {
    let known = known_files(store)?;
    if !is_reachable(&store.root, &known) {
        return Ok(None);
    }
    if !store.was_sent(RULES_KEY.0, RULES_KEY.1)? {
        store.atomic(|| {
            if !known.is_empty() {
                store.mark_sent(RELINK_KEY.0, RELINK_KEY.1)?;
            }
            store.mark_sent(RULES_KEY.0, RULES_KEY.1)
        })?;
    }
    // Part of the budget is kept for indexing, so a slow disk cannot stop all progress.
    let walk_deadline = deadline - budget / 3;
    let mut seen = HashSet::with_capacity(known.len());
    let mut pending = Vec::new();
    let mut walked = true;
    let mut unreadable = false;
    for entry in select::walker(&store.root) {
        if Instant::now() >= walk_deadline {
            walked = false;
            break;
        }
        let Ok(entry) = entry else {
            unreadable = true;
            continue;
        };
        let Some(found) = describe(store, &entry) else { continue };
        report.scanned += 1;
        seen.insert(found.path.clone());
        let unchanged = known.get(&found.path).is_some_and(|file| {
            !file.hash.is_empty() && file.size == found.size && file.mtime == found.mtime
        });
        if !unchanged {
            pending.push(found);
        }
    }

    if walked && !is_reachable(&store.root, &known) {
        return Ok(None);
    }
    if walked {
        let gone: Vec<&String> = known
            .keys()
            .filter(|path| !seen.contains(*path))
            .filter(|path| !unreadable || is_missing(&store.root.join(path)))
            .collect();
        if !gone.is_empty() {
            let names = Names::read(store)?;
            store.atomic(|| {
                gone.iter().try_for_each(|path| {
                    names.left(store, path, &[], None)?;
                    meaning::left(store, path)?;
                    store.file_gone(path)
                })
            })?;
        }
        for path in gone {
            // One that was never read was not in the memory for anyone to miss.
            if known[path].hash.is_empty() {
                continue;
            }
            report.removed += 1;
            if store::is_plain_path(path) && is_missing(&store.root.join(path)) {
                report.removed_paths.push(path.clone());
            }
        }
    }
    report.complete = walked;
    if pending.is_empty() {
        if walked {
            report.settled |= names::settle(store)?;
        }
        return Ok(walked.then_some(seen));
    }

    let fresh: Vec<String> = pending
        .iter()
        .filter(|found| known.get(&found.path).is_none_or(|file| file.hash.is_empty()))
        .map(|found| found.path.clone())
        .collect();
    if !walked {
        seen.extend(known.keys().cloned());
    }
    let paths = project_paths(store, seen);
    let finished = index_all(store, &known, &pending, &paths, deadline, report)?;
    report.complete &= finished;
    if known.values().any(|file| !file.hash.is_empty()) && !fresh.is_empty() {
        if fresh.len() <= MAX_RELINKED {
            relink(store, &fresh, &paths)?;
        } else {
            store.mark_sent(RELINK_KEY.0, RELINK_KEY.1)?;
        }
    }
    if report.complete {
        report.settled |= names::settle(store)?;
        return Ok(Some(known_files(store)?.into_keys().collect()));
    }
    report.links_pending = store.was_sent(RELINK_KEY.0, RELINK_KEY.1)?;
    Ok(None)
}

/// Reads the links of every file again when many new files left that for later.
fn relink_pending(store: &Store, files: HashSet<String>, budget: Duration, report: &mut SyncReport) -> Result<()> {
    if !store.was_sent(RELINK_KEY.0, RELINK_KEY.1)? {
        return Ok(());
    }
    if budget < RELINK_BUDGET {
        report.links_pending = true;
        return Ok(());
    }
    // Cleared first: files that arrive meanwhile ask for it again.
    store.clear_sent(RELINK_KEY.0)?;
    let sources: Vec<String> = files.iter().cloned().collect();
    let paths = project_paths(store, files);
    for some in sources.chunks(BATCH) {
        let links = read_links(store, some.iter().cloned(), &paths);
        store.atomic(|| links.iter().try_for_each(|(source, links)| store.set_links(source, links)))?;
    }
    report.settled = true;
    Ok(())
}

/// Reads files in parallel and saves them in short transactions. Returns false when time ran out.
fn index_all(
    store: &Store,
    known: &HashMap<String, Known>,
    pending: &[Found],
    paths: &Paths,
    deadline: Instant,
    report: &mut SyncReport,
) -> Result<bool> {
    let workers = thread::available_parallelism()
        .map_or(2, usize::from)
        .min(MAX_WORKERS)
        .min(pending.len());
    let root = store.root.as_path();
    let names = Names::read(store)?;
    let next = AtomicUsize::new(0);
    let mut saved = 0;
    thread::scope(|scope| {
        let (sender, receiver) = mpsc::sync_channel(BATCH);
        for _ in 0..workers {
            let sender = sender.clone();
            let next = &next;
            scope.spawn(move || {
                while Instant::now() < deadline
                    && let Some(found) = pending.get(next.fetch_add(1, Ordering::Relaxed))
                {
                    let before = known.get(&found.path).map(|file| file.hash.as_str());
                    let content = read(&root.join(&found.path), found, before, paths);
                    if sender.send((found, content)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(sender);
        while let Ok(first) = receiver.recv() {
            let (count, changes) = store.atomic(|| {
                let (mut count, mut changes) = (0, Vec::new());
                for (found, content) in iter::once(first).chain(receiver.try_iter()).take(BATCH) {
                    if is_current(&root.join(&found.path), found) {
                        changes.push((found.path.clone(), save(store, found, &content, &names)?));
                        count += 1;
                    }
                    if Instant::now() >= deadline {
                        break;
                    }
                }
                Ok((count, changes))
            })?;
            saved += count;
            changes.into_iter().for_each(|(path, saved)| note_change(report, path, saved));
            if Instant::now() >= deadline {
                break;
            }
        }
        Ok(saved == pending.len())
    })
}

fn note_change(report: &mut SyncReport, path: String, saved: Saved) {
    report.updated += usize::from(!matches!(saved, Saved::Same));
    match saved {
        Saved::Same | Saved::Updated => {}
        Saved::Restored => report.restored.push(path),
        Saved::MovedFrom(from) => report.moved.push(Move { from, to: path }),
    }
}

/// A disk that is not mounted looks like a missing or an empty folder, not like deleted files.
fn is_reachable(root: &Path, known: &HashMap<String, Known>) -> bool {
    fs::read_dir(root).is_ok_and(|mut entries| known.len() < 2 || entries.next().is_some())
}

/// Whether a change at `path` can affect the memory. Judges only the names, so it is cheap and may
/// say yes for a file that turns out to be ignored.
pub fn may_matter(root: &Path, path: &Path) -> bool {
    if path.strip_prefix(root).is_ok_and(|path| path == Path::new(".git/index")) {
        return select::tracks_others(root);
    }
    path.strip_prefix(root).is_ok_and(|path| store::is_plain_path(&path.to_string_lossy()) && select::may_matter(root, path))
}

/// Re-indexes one file. Accepts absolute paths and paths relative to the root.
pub fn sync_file(store: &Store, path: &Path) -> Result<()> {
    let Some(path) = store.rel_path(path) else { return Ok(()) };
    let absolute = store.root.join(&path);
    let found = select::walker_to(&store.root, absolute.clone())
        .filter_map(Result::ok)
        .filter_map(|entry| describe(store, &entry))
        .find(|found| found.path == path);
    let known = known_files(store)?;
    if !is_reachable(&store.root, &known) {
        return Ok(());
    }
    let before = known.get(&path);
    let mut report = SyncReport::default();
    let Some(found) = found else {
        if let Some(before) = before {
            Names::read(store)?.left(store, &path, &[], None)?;
            meaning::left(store, &path)?;
            store.file_gone(&path)?;
            if !before.hash.is_empty() && is_missing(&absolute) {
                report.removed_paths.push(path);
            }
            meaning::settle_places(store)?;
        }
        return report.settle(store);
    };
    let hash = before.map(|file| file.hash.as_str()).filter(|hash| !hash.is_empty());
    let paths = project_paths(store, known.keys().cloned().chain([path.clone()]));
    let content = read(&store.root.join(&path), &found, hash, &paths);
    let names = Names::read(store)?;
    let saved = store.atomic(|| match is_current(&absolute, &found) {
        true => save(store, &found, &content, &names),
        false => Ok(Saved::Same),
    })?;
    note_change(&mut report, path.clone(), saved);
    report.settle(store)?;
    if hash.is_none() && matches!(content, Content::Text(_)) {
        relink(store, &[path], &paths)?;
    }
    meaning::settle_places(store)?;
    Ok(())
}

fn known_files(store: &Store) -> Result<HashMap<String, Known>> {
    let mut query = store.conn.prepare_cached("SELECT path, hash, size, mtime FROM files")?;
    let files = query
        .query_map([], |row| {
            Ok((row.get(0)?, Known { hash: row.get(1)?, size: row.get(2)?, mtime: row.get(3)? }))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(files)
}

fn describe(store: &Store, entry: &ignore::DirEntry) -> Option<Found> {
    if !entry.file_type()?.is_file() {
        return None;
    }
    let metadata = entry.metadata().ok()?;
    if metadata.len() > select::MAX_FILE_BYTES {
        return None;
    }
    let relative = entry.path().strip_prefix(&store.root).ok()?.to_str().filter(|path| store::is_plain_path(path))?;
    Some(Found {
        path: if cfg!(windows) { relative.replace('\\', "/") } else { relative.to_owned() },
        size: metadata.len() as i64,
        mtime: modified_ms(&metadata)?,
        listed: store::now(),
    })
}

/// False when the file changed after it was listed. Whoever saw the newer version saves it, and an
/// older one must not replace it.
fn is_current(path: &Path, found: &Found) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|metadata| metadata.len() as i64 == found.size && modified_ms(&metadata) == Some(found.mtime))
}

fn modified_ms(metadata: &fs::Metadata) -> Option<i64> {
    Some(metadata.modified().ok()?.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64)
}

fn is_missing(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
}

fn read_text(path: &Path) -> Option<(String, String)> {
    let mut file = fs::File::open(path).ok()?.take(select::MAX_FILE_BYTES + 1);
    let mut bytes = Vec::new();
    // Binary files usually show it at once, so the rest is not read.
    file.by_ref().take(8192).read_to_end(&mut bytes).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    file.read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > select::MAX_FILE_BYTES || bytes.contains(&0) {
        return None;
    }
    let hash = blake3::hash(&bytes).to_hex().to_string();
    let mut text = String::from_utf8(bytes)
        .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned());
    // Some editors on Windows put a mark first, which would hide a heading or an import.
    if text.starts_with('\u{feff}') {
        text.drain(..'\u{feff}'.len_utf8());
    }
    Some((hash, text))
}

fn read(absolute: &Path, found: &Found, before: Option<&str>, paths: &Paths) -> Content {
    let Some((hash, original)) = read_text(absolute) else { return Content::Unusable };
    if before == Some(hash.as_str()) {
        return Content::Same(hash);
    }
    let redacted = digest::redact(&original);
    let chunks = text::chunks(&found.path, &original, &redacted)
        .into_iter()
        .map(|chunk| Prepared {
            title_terms: text::search_terms(&chunk.title),
            body_terms: text::search_terms(&chunk.body),
            chunk,
        })
        .collect();
    Content::Text(Box::new(Indexed {
        row: FileRow {
            path: found.path.clone(),
            hash,
            size: found.size,
            mtime: found.mtime_to_store(),
            tokens: original.chars().count().div_ceil(4) as i64,
            summary: text::summary(&found.path, &redacted),
            ..FileRow::default()
        },
        chunks,
        links: paths.links(&found.path, &redacted),
        about: about::about(&found.path, &redacted),
    }))
}

fn save(store: &Store, found: &Found, content: &Content, names: &Names) -> Result<Saved> {
    let indexed = match content {
        Content::Same(hash) => {
            // Another process may have saved a different version since the list was read.
            store
                .conn
                .prepare_cached(
                    "UPDATE files SET size = ?2, mtime = ?3
                     WHERE path = ?1 AND hash = ?4 AND (size <> ?2 OR mtime <> ?3)",
                )?
                .execute(params![found.path, found.size, found.mtime_to_store(), hash])?;
            return Ok(Saved::Same);
        }
        Content::Unusable => {
            names.left(store, &found.path, &[], Some(found.mtime))?;
            meaning::left(store, &found.path)?;
            store.file_gone(&found.path)?;
            return Ok(Saved::Same);
        }
        Content::Text(indexed) => indexed,
    };
    let path = found.path.as_str();
    let is_new = store.file(path)?.is_none_or(|file| file.hash.is_empty());
    if !is_new {
        let now: Vec<&str> = indexed.chunks.iter().map(|part| part.chunk.body.as_str()).collect();
        names.left(store, path, &now, Some(found.mtime))?;
    }
    store.drop_chunks("file", path)?;
    let path_terms = text::search_terms(path);
    let mut chunk_row = store.conn.prepare_cached(
        "INSERT INTO chunks (kind, ref, path, title, line_start, body)
         VALUES ('file', ?1, ?1, ?2, ?3, ?4)",
    )?;
    let mut search_row = store.conn.prepare_cached(
        "INSERT INTO chunks_fts (rowid, title, path_terms, body) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for Prepared { chunk, title_terms, body_terms } in &indexed.chunks {
        chunk_row.execute(params![path, chunk.title, chunk.line, chunk.body])?;
        search_row.execute(params![
            store.conn.last_insert_rowid(),
            title_terms,
            path_terms,
            body_terms
        ])?;
    }
    store.upsert_file(&indexed.row)?;
    store.set_links(path, &indexed.links)?;
    // A note written before the file was indexed describes the version seen now.
    store
        .conn
        .prepare_cached("UPDATE note_files SET hash = ?2 WHERE path = ?1 AND hash = ''")?
        .execute([path, &indexed.row.hash])?;
    let mut saved = Saved::Updated;
    if is_new {
        names::remember_gone(store, path)?;
        if store.file_back(path, &indexed.row.hash)? {
            saved = Saved::Restored;
        } else if indexed.row.size > 0
            && let Some(from) = moved_from(store, path, &indexed.row.hash)?
        {
            meaning::left(store, &from)?;
            store.file_moved(&from, path)?;
            saved = Saved::MovedFrom(from);
        }
    }
    meaning::save(store, path, &indexed.about, &indexed.row.hash)?;
    store.index_purposes(path)?;
    names::compare_versions(store, path, &indexed.row.hash)?;
    Ok(saved)
}

/// The file with this content that is no longer where it was. Among several, the one with the same
/// name; if that does not settle it, none: a wrong guess would mix up what is known.
fn moved_from(store: &Store, path: &str, hash: &str) -> Result<Option<String>> {
    let mut left = store.paths_with_hash(hash)?;
    left.retain(|old| {
        let was = store.root.join(old);
        // Where case does not matter, the old spelling still opens the renamed file.
        let respelled = || {
            old.to_lowercase() == path.to_lowercase()
                && fs::canonicalize(&was).ok() == fs::canonicalize(store.root.join(path)).ok()
        };
        old != path && (is_missing(&was) || respelled())
    });
    if left.len() > 1 {
        let name = path.rsplit('/').next();
        left.retain(|old| old.rsplit('/').next() == name);
    }
    Ok(if left.len() == 1 { left.pop() } else { None })
}

/// Adds the links that unchanged files already had to files that have just appeared.
fn relink(store: &Store, fresh: &[String], paths: &Paths) -> Result<()> {
    let mut sources = HashSet::new();
    let mut query = store.conn.prepare_cached(
        "SELECT DISTINCT ref FROM chunks WHERE kind = 'file' AND id IN
           (SELECT rowid FROM chunks_fts WHERE chunks_fts MATCH ?1 LIMIT 200)",
    )?;
    let mut children = store
        .conn
        .prepare_cached("SELECT path FROM files WHERE substr(path, 1, length(?1)) = ?1 AND path LIKE '%.rs' LIMIT 200")?;
    for path in fresh {
        // Modules refer to the file above them as `crate` or `super`, not by its name.
        if let Some(module) = path.strip_suffix(".rs") {
            let folder = match module.rsplit_once('/') {
                Some((folder, "lib" | "main" | "mod")) => folder,
                _ => module,
            };
            for source in children.query_map([format!("{folder}/")], |row| row.get::<_, String>(0))? {
                sources.insert(source?);
            }
        }
        let mut parts = path.rsplit('/');
        let stem = parts.next().and_then(|name| name.split('.').next()).unwrap_or_default();
        // Files such as index.ts, mod.rs or __init__.py are referred to by their folder.
        let name = match stem {
            "index" | "mod" | "lib" | "__init__" | "README" => parts.find(|part| *part != "src").unwrap_or(stem),
            _ => stem,
        };
        if !name.contains(char::is_alphanumeric) {
            continue;
        }
        let phrase = format!("body : \"{}\"", name.replace('"', ""));
        for source in query.query_map([phrase], |row| row.get::<_, String>(0))? {
            sources.insert(source?);
        }
    }
    let links = read_links(store, sources.into_iter().filter(|source| !fresh.contains(source)), paths);
    if links.is_empty() {
        return Ok(());
    }
    store.atomic(|| links.iter().try_for_each(|(source, links)| store.set_links(source, links)))
}

fn read_links(store: &Store, sources: impl Iterator<Item = String>, paths: &Paths) -> Vec<(String, Vec<String>)> {
    sources
        .filter_map(|source| {
            let (_, content) = read_text(&store.root.join(&source))?;
            let links = paths.links(&source, &digest::redact(&content));
            Some((source, links))
        })
        .collect()
}

fn project_paths(store: &Store, files: impl IntoIterator<Item = String>) -> Paths {
    Paths::with_names(files, |path| read_text(&store.root.join(path)).map(|(_, text)| text))
}

fn is_busy(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<rusqlite::Error>().and_then(rusqlite::Error::sqlite_error_code),
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
    )
}
