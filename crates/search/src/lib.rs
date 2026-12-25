//! Finds what the project already knows and packs it for an agent.

mod pack;
mod rank;
mod similar;
mod terms;

pub use pack::{brief, file_context, packet, reminders};
pub use similar::{original, similar};

use anyhow::Result;
use serde::Serialize;
use store::Store;

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    /// file, note, chat or error.
    pub kind: String,
    /// Path, note id, event id or error id, depending on `kind`.
    #[serde(rename = "ref")]
    pub reference: String,
    pub path: Option<String>,
    pub title: String,
    pub line: Option<i64>,
    pub snippet: String,
    /// Higher is better.
    pub score: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Similar {
    pub path: String,
    pub title: String,
    /// From 0 to 1.
    pub score: f64,
}

/// Everything that matches `q`, best first, however weak. `packet` is the one that holds back.
pub fn search(store: &Store, q: &str, limit: usize) -> Result<Vec<Hit>> {
    let query = rank::Query::new(q);
    Ok(rank::rank(store, &query, None)?
        .into_iter()
        .take(limit)
        .map(|ranked| ranked.with_snippet(&query))
        .collect())
}
