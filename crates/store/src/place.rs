//! Finds the memory of a project whose folder was moved or renamed, and sets a damaged one aside.

use crate::{Store, now, paths, registry};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

const FOLDER: &str = "folder.json";

/// Kept beside each memory: the folder it is about, and what the disk calls that folder wherever it is.
#[derive(PartialEq, Serialize, Deserialize)]
struct Folder {
    root: PathBuf,
    mark: String,
}

/// The same after a rename or a move within the disk, and different for a copy. `None` where the system
/// does not tell.
#[cfg(unix)]
fn mark(folder: &Path) -> Option<String> {
    let found = fs::metadata(folder).ok()?;
    let made = found.created().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(format!("{}-{}", std::os::unix::fs::MetadataExt::ino(&found), made.as_nanos()))
}

#[cfg(not(unix))]
fn mark(_: &Path) -> Option<String> {
    None
}

fn read(memory: &Path) -> Option<Folder> {
    serde_json::from_slice(&fs::read(memory.join(FOLDER)).ok()?).ok()
}

/// Notes which folder the memory at `db` is about. Without it only a later move goes unnoticed.
pub(crate) fn remember(db: &Path, root: &Path) {
    let (Some(memory), Some(mark)) = (db.parent(), mark(root)) else { return };
    let folder = Folder { root: root.to_path_buf(), mark };
    if read(memory).as_ref() == Some(&folder) {
        return;
    }
    let draft = memory.join(format!("{FOLDER}.{}.tmp", std::process::id()));
    if let Ok(text) = serde_json::to_vec(&folder) {
        let _ = fs::write(&draft, text).and_then(|()| fs::rename(&draft, memory.join(FOLDER)));
    }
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
    paths::db_path(&root).is_ok_and(|db| db.is_file()) || earlier(&data, &root).is_some()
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
                    && match fs::canonicalize(&old.root) {
                        Ok(now) => now == root,
                        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
                    }
            })
    });
    // Two that match would be a guess, so neither is taken.
    found.next().filter(|_| found.next().is_none())
}

/// Brings along the memory of a folder that had another path. Call it when `root` has no memory yet.
pub(crate) fn follow(data: &Path, db: &Path, root: &Path) -> Result<()> {
    let Some(home) = db.parent() else { return Ok(()) };
    if earlier(data, root).is_none() {
        return Ok(());
    }
    registry::update(|projects, ignored| {
        // Another process may have done it while this one waited for the lock.
        if db.exists() {
            return;
        }
        if let Some(old) = earlier(data, root)
            && fs::rename(&old, home).is_ok()
        {
            projects.retain(|project| old.file_name() != Some(project.id.as_ref()));
            // A forgotten project stays forgotten until someone adds it by name.
            for id in ignored.iter_mut().filter(|id| old.file_name() == Some(id.as_ref())) {
                *id = paths::project_id(root);
            }
        }
    })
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
