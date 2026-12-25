//! Finds the memory of a project whose folder was moved or renamed, and sets a damaged one aside.

use crate::{Store, now, paths, registry};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const FOLDER: &str = "folder.json";
const MANY: usize = 8;
/// The commit of a folder is noted again after this long.
const A_DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Kept beside each memory: the folder it is about, and what the disk calls that folder wherever it is.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
struct Folder {
    root: PathBuf,
    mark: String,
    /// Other folders that were at this path before, and may only have moved.
    #[serde(default)]
    before: Vec<String>,
    /// Commits it was seen at, and a hash of its remote's address: they tell a new clone from another project.
    #[serde(default)]
    commits: Vec<String>,
    #[serde(default)]
    remote: Option<String>,
    /// Another project took its path, so it waits here until its folder is opened where it is now.
    #[serde(default)]
    waits: bool,
}

/// The same after a rename or a move within the disk, and different for a copy. `None` where the system
/// does not tell.
#[cfg(unix)]
pub(crate) fn mark(folder: &Path) -> Option<String> {
    let found = fs::metadata(folder).ok()?;
    let made = found.created().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(format!("{}-{}", std::os::unix::fs::MetadataExt::ino(&found), made.as_nanos()))
}

#[cfg(not(unix))]
pub(crate) fn mark(_: &Path) -> Option<String> {
    None
}

fn read(memory: &Path) -> Option<Folder> {
    serde_json::from_slice(&fs::read(memory.join(FOLDER)).ok()?).ok()
}

fn write(memory: &Path, folder: &Folder) -> Result<()> {
    let draft = memory.join(format!("{FOLDER}.{}.tmp", std::process::id()));
    fs::write(&draft, serde_json::to_vec(folder)?)?;
    Ok(fs::rename(&draft, memory.join(FOLDER))?)
}

/// Notes which folder the memory at `db` is about. Without it only a later move goes unnoticed.
pub(crate) fn remember(db: &Path, root: &Path) {
    let (Some(memory), Some(mark)) = (db.parent(), mark(root)) else { return };
    let old = read(memory);
    let is_fresh = fs::metadata(memory.join(FOLDER))
        .and_then(|file| file.modified())
        .is_ok_and(|then| then.elapsed().is_ok_and(|age| age < A_DAY));
    if let Some(old) = &old
        && (old.root.as_path(), &old.mark, old.waits) == (root, &mark, false)
        && is_fresh
        && !(old.commits.is_empty() && root.join(".git").exists())
    {
        return;
    }
    let mut folder = old.clone().unwrap_or_default();
    if old.is_some() && folder.mark != mark && !folder.before.contains(&folder.mark) {
        folder.before.push(folder.mark);
    }
    folder.before.retain(|other| *other != mark);
    folder.mark = mark;
    folder.root = root.to_path_buf();
    folder.waits = false;
    if let Some(git) = Git::of(root) {
        folder.remote = git.remote().or(folder.remote);
        if let Some(commit) = git.commit().filter(|commit| !folder.commits.contains(commit)) {
            folder.commits.push(commit);
        }
    }
    for list in [&mut folder.before, &mut folder.commits] {
        list.drain(..list.len().saturating_sub(MANY));
    }
    if old.as_ref() != Some(&folder) || !is_fresh {
        let _ = write(memory, &folder);
    }
}

/// What a repository says about itself, read from its files so that no hook waits for Git.
struct Git {
    own: PathBuf,
    shared: PathBuf,
}

impl Git {
    fn of(root: &Path) -> Option<Self> {
        let git = root.join(".git");
        let own = match fs::read_to_string(&git) {
            Ok(link) => root.join(link.strip_prefix("gitdir:")?.trim()),
            Err(_) if git.is_dir() => git,
            Err(_) => return None,
        };
        let shared = fs::read_to_string(own.join("commondir")).map_or_else(|_| own.clone(), |to| own.join(to.trim()));
        Some(Self { own, shared })
    }

    fn commit(&self) -> Option<String> {
        let head = fs::read_to_string(self.own.join("HEAD")).ok()?;
        let commit = match head.trim().strip_prefix("ref: ") {
            None => head,
            Some(name) => fs::read_to_string(self.shared.join(name)).ok().or_else(|| {
                let packed = fs::read_to_string(self.shared.join("packed-refs")).ok()?;
                packed.lines().find_map(|line| Some(line.strip_suffix(name)?.strip_suffix(' ')?.to_owned()))
            })?,
        };
        let commit = commit.trim();
        (commit.len() >= 40 && commit.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| commit.to_owned())
    }

    /// A hash, because an address may hold a password.
    fn remote(&self) -> Option<String> {
        let config = fs::read_to_string(self.shared.join("config")).ok()?;
        let (_, origin) = config.split_once("[remote \"origin\"]")?;
        let address = origin
            .lines()
            .skip(1)
            .take_while(|line| !line.trim_start().starts_with('['))
            .find_map(|line| line.trim().strip_prefix("url")?.trim_start().strip_prefix('='))?;
        Some(blake3::hash(address.trim().as_bytes()).to_hex()[..16].to_owned())
    }

    /// Whether it has this commit. Only asked when a folder was replaced.
    fn has(&self, commit: &str) -> bool {
        std::process::Command::new("git")
            .arg("--git-dir")
            .arg(&self.shared)
            .args(["cat-file", "-e", commit])
            .env("GIT_NO_LAZY_FETCH", "1")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }
}

enum Now {
    /// The same project, or nothing proves that it is not: it keeps the memory.
    Same,
    /// A clone that is not finished. It is looked at again the next time.
    Unfinished,
    Another,
}

/// What is in the folder that took the place of the one this memory was about.
fn compare(old: &Folder, db: &Path, root: &Path) -> Now {
    let Some(git) = Git::of(root) else { return Now::Same };
    let remote = git.remote();
    if remote.is_some() && remote == old.remote {
        return Now::Same;
    }
    if remote.is_some() && !git.own.join("index").exists() {
        return Now::Unfinished;
    }
    let files = known_files(db).unwrap_or_default();
    let there = files.iter().filter(|path| root.join(path).exists()).count();
    if files.is_empty() || there * 2 >= files.len() {
        return Now::Same;
    }
    // The few files in common may be the ones every project has. A history in common settles it.
    if git.commit().is_some() && old.commits.iter().any(|commit| git.has(commit)) {
        return Now::Same;
    }
    Now::Another
}

fn known_files(db: &Path) -> Result<Vec<String>> {
    let conn = rusqlite::Connection::open(db)?;
    conn.busy_timeout(crate::BUSY_TIMEOUT)?;
    let mut query = conn.prepare("SELECT path FROM files WHERE hash != '' LIMIT 5000")?;
    let files = query.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(files)
}

/// When another project took the path of this memory's folder, puts the memory where that folder finds it
/// wherever it is opened next. False when the folder cannot be told yet.
pub(crate) fn make_way(data: &Path, db: &Path, root: &Path) -> Result<bool> {
    let (Some(home), Some(mark_now)) = (db.parent(), mark(root)) else { return Ok(true) };
    let replaced = || read(home).filter(|old| old.mark != mark_now);
    let Some(old) = replaced() else { return Ok(true) };
    match compare(&old, db, root) {
        Now::Same => return Ok(true),
        Now::Unfinished => return Ok(false),
        Now::Another => {}
    }
    let mut done = Ok(());
    registry::update(|_, ignored| {
        // Another process may have done it while this one waited for the lock.
        let Some(old) = replaced() else { return };
        let id = blake3::hash(format!("{}{}", old.mark, old.root.display()).as_bytes()).to_hex()[..16].to_owned();
        done = write(home, &Folder { waits: true, ..old })
            .and_then(|()| Ok(fs::rename(home, data.join("projects").join(&id))?));
        if done.is_ok() && ignored.contains(&paths::project_id(root)) {
            ignored.push(id);
        }
    })?;
    done.context("cannot keep the memory of the project that was here before apart")?;
    Ok(true)
}

/// Every folder that still has its memory, to start a lost project list again.
pub(crate) fn known(data: &Path) -> Vec<PathBuf> {
    memories(data)
        .filter_map(|memory| {
            let root = read(&memory)?.root;
            let id = memory.file_name()?.to_str()?.to_owned();
            (root.is_dir() && paths::project_id(&root) == id).then_some(root)
        })
        .collect()
}

fn memories(data: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(data.join("projects")).into_iter().flatten().flatten().map(|entry| entry.path())
}

/// Whether this project has a memory, also when its folder was moved or renamed since. It creates nothing.
pub fn has_memory(root: &Path) -> bool {
    let root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let Ok(data) = paths::data_dir() else { return false };
    paths::db_path(&root).is_ok_and(|db| db.is_file()) || earlier(&data, &root).or_else(|| shared(&data, &root)).is_some()
}

/// The id this folder had before it was moved or renamed, while its memory still waits there.
pub(crate) fn earlier_id(root: &Path) -> Option<String> {
    let root = fs::canonicalize(root).ok()?;
    Some(earlier(&paths::data_dir().ok()?, &root)?.file_name()?.to_str()?.to_owned())
}

/// The memory of this folder under the path it had before.
fn earlier(data: &Path, root: &Path) -> Option<PathBuf> {
    let mark_now = mark(root)?;
    let home = paths::project_id(root);
    let mut found = memories(data).filter(|memory| {
        !memory.ends_with(&home)
            && memory.join("memory.db").is_file()
            && read(memory).is_some_and(|old| {
                old.mark == mark_now
                    // Something still at the old path keeps its memory, unless only the spelling changed.
                    && (old.waits || match fs::canonicalize(&old.root) {
                        Ok(now) => now == root,
                        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
                    })
            })
    });
    // Two that match would be a guess, so neither is taken.
    found.next().filter(|_| found.next().is_none())
}

/// The memory that stayed at the old path of this folder with something that looked the same, such as a new clone.
fn shared(data: &Path, root: &Path) -> Option<PathBuf> {
    let mark_now = mark(root)?;
    memories(data).find(|memory| {
        memory.join("memory.db").is_file() && read(memory).is_some_and(|other| other.before.contains(&mark_now))
    })
}

/// Brings along the memory of a folder that had another path. Call it when `root` has no memory yet.
pub(crate) fn follow(data: &Path, db: &Path, root: &Path) -> Result<()> {
    let Some(home) = db.parent() else { return Ok(()) };
    if earlier(data, root).is_none() && shared(data, root).is_none() {
        return Ok(());
    }
    let mut copied = Ok(());
    registry::update(|projects, ignored| {
        // Another process may have done it while this one waited for the lock.
        if db.exists() {
            return;
        }
        if let Some(old) = earlier(data, root) {
            if fs::rename(&old, home).is_ok() {
                projects.retain(|project| old.file_name() != Some(project.id.as_ref()));
                // A forgotten project stays forgotten until someone adds it by name.
                for id in ignored.iter_mut().filter(|id| old.file_name() == Some(id.as_ref())) {
                    *id = paths::project_id(root);
                }
            }
        } else if let Some(other) = shared(data, root) {
            copied = copy(&other, db);
        }
    })?;
    copied.context("cannot copy the memory this folder had")
}

/// Both folders keep everything: nothing says which of them a note was about.
fn copy(from: &Path, db: &Path) -> Result<()> {
    let home = db.parent().context("the memory has no folder")?;
    paths::create_private_dir(home)?;
    let draft = home.join("memory.db.tmp");
    paths::private_file(fs::OpenOptions::new().create(true).truncate(true).write(true), &draft)?;
    let source = rusqlite::Connection::open(from.join("memory.db"))?;
    source.busy_timeout(crate::BUSY_TIMEOUT)?;
    source.execute("VACUUM INTO ?1", [draft.to_str().context("the data folder is not valid text")?])?;
    let copied = rusqlite::Connection::open(&draft)?;
    copied.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    copied.close().map_err(|(_, error)| error)?;
    Ok(fs::rename(&draft, db)?)
}

/// Moves a damaged memory out of the way, next to the new one, and starts again. Nothing is deleted.
pub(crate) fn start_again(db: &Path, root: &Path) -> Result<Store> {
    let mut result = None;
    registry::update(|_, _| {
        result = Some(match Store::open_at(db, root) {
            Err(error) if crate::is_damaged(&error) => {
                let aside = format!("memory.damaged-{}.db", now());
                ["-wal", "-shm", ""]
                    .iter()
                    .try_for_each(|end| {
                        let file = |name: &str| db.with_file_name(format!("{name}{end}"));
                        match fs::rename(file("memory.db"), file(&aside)) {
                            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                            _ => Ok(()),
                        }
                    })
                    .context("cannot set the damaged memory aside")
                    .and_then(|()| Store::open_at(db, root))
            }
            // Another process already did it.
            other => other,
        });
    })?;
    result.context("the memory was not opened")?
}
