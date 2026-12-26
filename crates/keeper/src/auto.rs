//! The tidying that nobody has to ask for: only what is certain, once a day, and everything can be undone.

use crate::run::tidy;
use anyhow::{Context, Result};
use rusqlite::{OptionalExtension, params};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};
use store::Store;

const OWNER: &str = "memorie:keeper";
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// It runs beside an agent that is working, so it gives way soon.
const TIME: Duration = Duration::from_secs(10);
const WAIT: Duration = Duration::from_millis(500);
const OFF: &str = "keeper.off";
pub(crate) const AUTOMATIC: &str = "automatic";

/// Tidies the memory of the project at `root`, at most once a day whatever the number of processes. No agent is
/// asked, nothing is printed, and a project without a memory gets none.
pub fn auto(root: &Path) -> Result<()> {
    // Not part of any memory, and a promise also with the tidying off.
    let _ = store::registry::tidy_chats();
    if !is_auto()? || !store::db_path(root)?.exists() {
        return Ok(());
    }
    let store = Store::open(root)?;
    store.conn.busy_timeout(WAIT)?;
    if !claim(&store)? {
        return Ok(());
    }
    let until = Instant::now() + TIME;
    tidy(&store, Some(AUTOMATIC), until)?;
    while Instant::now() < until && store.trim_old_outputs()? > 0 {}
    Ok(())
}

/// Turns the daily tidying on or off for every project of this computer. `memorie keeper --run` works either way.
pub fn set_auto(on: bool) -> Result<()> {
    let data = store::data_dir()?;
    let mark = data.join(OFF);
    if !on {
        store::private_dir(&data)?;
        return fs::write(&mark, "").with_context(|| format!("cannot write {}", mark.display()));
    }
    match fs::remove_file(&mark) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(error).with_context(|| format!("cannot remove {}", mark.display()))
        }
        _ => Ok(()),
    }
}

pub fn is_auto() -> Result<bool> {
    Ok(!store::data_dir()?.join(OFF).try_exists()?)
}

/// The last automatic run that changed something, as text for a person or an agent. Empty when there is none.
pub fn last_auto(store: &Store) -> Result<String> {
    let last: Option<(i64, i64, String, String)> = store
        .conn
        .query_row(
            "SELECT id, ts, status, report FROM keeper_runs WHERE agent = ?1 ORDER BY id DESC LIMIT 1",
            [AUTOMATIC],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let Some((id, ts, status, report)) = last else { return Ok(String::new()) };
    let report: serde_json::Value = serde_json::from_str(&report).unwrap_or_default();
    let ago = match (store::now() - ts).max(0) / (60 * 60 * 1000) {
        0 => "less than an hour ago".to_owned(),
        1 => "1 hour ago".to_owned(),
        hours @ 2..48 => format!("{hours} hours ago"),
        hours => format!("{} days ago", hours / 24),
    };
    let mut text = format!("Last automatic run: {id}, {ago}\n");
    for change in report["changes"].as_array().into_iter().flatten().filter_map(|change| change.as_str()) {
        text += &format!("  {change}\n");
    }
    text += &if status == "undone" { "It was undone\n".to_owned() } else { format!("Undo with: memorie keeper --undo {id}\n") };
    Ok(text)
}

/// Whether this process is the one that tidies today.
fn claim(store: &Store) -> Result<bool> {
    store.atomic(|| {
        let now = store::now();
        let last: Option<i64> = store
            .conn
            .query_row("SELECT max(CAST(item AS INTEGER)) FROM sent WHERE session = ?1", [OWNER], |row| row.get(0))?;
        // A clock that was put back must not stop it for long.
        if last.is_some_and(|last| (now - last).abs() < DAY_MS) {
            return Ok(false);
        }
        store.conn.execute("DELETE FROM sent WHERE session = ?1", [OWNER])?;
        store.conn.execute("INSERT INTO sent (session, item) VALUES (?1, ?2)", params![OWNER, now.to_string()])?;
        Ok(true)
    })
}
