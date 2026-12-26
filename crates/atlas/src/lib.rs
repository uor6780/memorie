//! The project as agents see it: compact text to read, and batches to write what they learned.

mod batch;
mod brief;
mod bridge;
mod project;
mod view;

pub use batch::{apply, is_path};
pub use brief::brief;
pub use bridge::{allow_files, files_allowed, files_allowed_in, ingest, publish};
pub use view::{outline, overview, todo, zoom};

use serde::Serialize;
use std::fmt;

/// Default size of a view: about 1,200 tokens.
pub const MAX_CHARS: usize = 4800;
pub const MAX_PURPOSE: usize = 160;
pub const MAX_WHY: usize = 200;
/// Problems written out in a report, so a broken batch cannot flood an agent.
const MAX_SHOWN: usize = 30;
pub const DEFAULT_GUIDE: &str = "start";

/// The result of a batch. Valid items are saved even when others are not.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ApplyReport {
    pub saved: usize,
    /// Items that were already stored as they are.
    pub unchanged: usize,
    pub problems: Vec<Problem>,
    /// Errors the batch marked as fixed.
    pub closed: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    /// Where it is in the batch, such as `files[2]`.
    pub item: String,
    /// What is wrong and how to fix it.
    pub fix: String,
}

impl fmt::Display for ApplyReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "saved {}, unchanged {}, not saved {}", self.saved, self.unchanged, self.problems.len())?;
        for problem in self.problems.iter().take(MAX_SHOWN) {
            write!(f, "\n{}: {}", problem.item, problem.fix)?;
        }
        if self.problems.len() > MAX_SHOWN {
            write!(f, "\n+{} more", self.problems.len() - MAX_SHOWN)?;
        }
        if !self.closed.is_empty() {
            let ids: Vec<_> = self.closed.iter().map(|id| format!("error:{id}")).collect();
            write!(f, "\nclosed {}; each opens again if it is seen again, or with `memorie errors --reopen <id>`", ids.join(", "))?;
        }
        Ok(())
    }
}

/// Something important that nobody has described yet, or whose description may be old.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Gap {
    /// `project`, `folder:<path>` or `file:<path>`, as in `store::Purpose`.
    pub subject: String,
    /// Why it matters: its size, links or recent edits.
    pub reason: String,
    pub may_be_old: bool,
}

/// A guide for agents, embedded from `guides/`.
pub fn guide(topic: &str) -> Option<&'static str> {
    Some(match topic {
        "start" => include_str!("../../../guides/start.md"),
        "read-map" => include_str!("../../../guides/read-map.md"),
        "build-map" => include_str!("../../../guides/build-map.md"),
        "learn" => include_str!("../../../guides/learn.md"),
        "cli" => include_str!("../../../guides/cli.md"),
        "files" => include_str!("../../../guides/files.md"),
        _ => return None,
    })
}
