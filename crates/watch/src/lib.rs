//! Keeps the memory of an open project up to date while its files change.

use anyhow::{Context, Result};
use index::SyncReport;
use notify::{Event, EventKind, RecursiveMode, Watcher as _};
use std::{
    path::Path,
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};
use store::Store;

/// Editors that save by deleting and renaming are done well within this time.
const QUIET: Duration = Duration::from_millis(120);
/// A project that never stops changing is still read this often.
const LONGEST_WAIT: Duration = Duration::from_secs(1);
const RETRY: Duration = Duration::from_millis(500);
/// A folder that stays away, such as a disk that is not mounted, is looked for less and less often.
const LONGEST_RETRY: Duration = Duration::from_secs(8);
const BUDGET: Duration = Duration::from_secs(20);

/// Watching stops when this is dropped.
pub struct Watcher {
    _events: notify::RecommendedWatcher,
}

/// Reads what changed since the last time, then calls `on_change` from its own thread every time files
/// change in a way the memory cares about.
pub fn start(root: &Path, on_change: impl Fn(&SyncReport) + Send + 'static) -> Result<Watcher> {
    let store = Store::open(root)?;
    let root = store.root.clone();
    let (sender, receiver) = mpsc::channel();
    let watched = root.clone();
    let mut events = notify::recommended_watcher(move |event: notify::Result<Event>| {
        let matters = match &event {
            Ok(event) if matches!(event.kind, EventKind::Access(_)) => false,
            Ok(event) => {
                event.need_rescan()
                    || event.paths.iter().any(|path| index::may_matter(&watched, path))
            }
            Err(_) => true,
        };
        if matters {
            let _ = sender.send(());
        }
    })
    .context("cannot watch the project")?;
    events
        .watch(&root, RecursiveMode::Recursive)
        .with_context(|| format!("cannot watch {}", root.display()))?;
    thread::Builder::new()
        .name("memorie-watch".into())
        .spawn(move || follow(store, &receiver, on_change))?;
    Ok(Watcher { _events: events })
}

fn follow(mut store: Store, events: &Receiver<()>, on_change: impl Fn(&SyncReport)) {
    let mut retry = RETRY;
    loop {
        if store.is_replaced()
            && let Ok(now) = Store::open(&store.root)
        {
            store = now;
        }
        // An error here is a busy or missing memory: the files are still on disk to be read later.
        let complete = index::sync(&store, BUDGET).is_ok_and(|report| {
            if report.changed() {
                on_change(&report);
            }
            report.complete
        });
        let first = match complete {
            true => events.recv().map_err(|_| RecvTimeoutError::Disconnected),
            false => events.recv_timeout(retry),
        };
        match first {
            Ok(()) => retry = RETRY,
            Err(RecvTimeoutError::Timeout) => {
                retry = (retry * 2).min(LONGEST_RETRY);
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let started = Instant::now();
        while started.elapsed() < LONGEST_WAIT {
            match events.recv_timeout(QUIET) {
                Ok(()) => {}
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}
