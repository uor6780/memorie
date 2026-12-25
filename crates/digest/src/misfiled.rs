//! Repairs what versions up to 0.1.2 saved: a check that ran in another folder counted for the project of the chat.

use crate::{closes, is_check, named, place::homes};
use anyhow::Result;
use rusqlite::params;
use std::{path::{Path, PathBuf}, time::Duration};
use store::{ErrorRow, Store};

const OWNER: &str = "memorie";
const DONE: &str = "repair:misfiled-errors:1";

/// A hook may be waiting. What is not done now is done the next time.
const WAIT: Duration = Duration::from_millis(500);

enum Fate {
    Stay,
    Close,
    Move(PathBuf),
}

/// Moves each open error to the known project where its command ran, and closes the ones that belong nowhere. Runs
/// once for each memory. Nothing is deleted: here they stay as closed errors.
pub fn repair(store: &Store) -> Result<()> {
    if store.was_sent(OWNER, DONE)? {
        return Ok(());
    }
    let mut leaving = Vec::new();
    for error in store.open_errors()? {
        match fate(store, &error) {
            Fate::Stay => continue,
            Fate::Close => {}
            // The other memory is written first, and adopting twice changes nothing, so a stop in between is safe.
            Fate::Move(root) => {
                let other = Store::open(&root)?;
                other.conn.busy_timeout(WAIT)?;
                adopt(store, &other, &error)?;
            }
        }
        leaving.push(error.id);
    }
    store.atomic(|| {
        for id in leaving {
            store.close_error(id)?;
            store.drop_chunks("error", &id.to_string())?;
        }
        store.mark_sent(OWNER, DONE)?;
        Ok(())
    })
}

fn fate(store: &Store, error: &ErrorRow) -> Fate {
    let homes = homes(&error.command, &store.root, &store.root);
    let is_in = |root: &Path| error.path.as_ref().is_none_or(|path| root.join(path).exists());
    match homes.as_slice() {
        [] => Fate::Stay,
        homes if homes.contains(&Some(store.root.clone())) => Fate::Stay,
        [Some(root)] if !root.is_dir() => Fate::Stay,
        // A program that is not a check only counts with a file, as in the hook.
        [Some(root)] if is_in(root) && (error.path.is_some() || is_check(&error.command)) => Fate::Move(root.clone()),
        [Some(_)] => Fate::Close,
        // Nobody knows where it ran, so only what clearly is not from here leaves.
        _ if is_in(&store.root) => Fate::Stay,
        _ => Fate::Close,
    }
}

fn adopt(from: &Store, to: &Store, error: &ErrorRow) -> Result<()> {
    let error = &ErrorRow { command: named(&error.command, &from.root, &to.root), ..error.clone() };
    to.atomic(|| {
        let Some(id) = to.adopt_error(error)? else { return Ok(()) };
        for memory in [from, to] {
            let passes = memory
                .conn
                .prepare_cached("SELECT command FROM runs WHERE ok = 1 AND ts > ?1")?
                .query_map(params![error.last_ts], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?;
            if passes.iter().any(|pass| closes(&memory.root, pass, &to.root, error)) {
                to.close_error(id)?;
            }
        }
        Ok(())
    })
}
