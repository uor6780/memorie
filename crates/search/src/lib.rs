//! Finds what the project already knows and packs it for an agent.

mod pack;
mod rank;
mod similar;
mod terms;

pub use pack::{file_context, reminders};
pub use similar::{original, similar};
pub use terms::{Concept, Stem, concepts, vocabulary, words};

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

/// Everything that matches `q`, best first, however weak. `reminders` is the one that holds back.
pub fn search(store: &Store, q: &str, limit: usize) -> Result<Vec<Hit>> {
    let mut query = rank::Query::asked(q);
    let mut found = rank::rank_asked(store, &query, limit)?;
    if found.is_empty() && query.drop_literal(q) {
        found = rank::rank_asked(store, &query, limit)?;
    }
    found
        .into_iter()
        .map(|ranked| with_state(store, ranked.with_snippet(&query)))
        .collect()
}

/// Says what a description or an error is, and whether it still holds: their text alone reads as a fact.
fn with_state(store: &Store, mut hit: Hit) -> Result<Hit> {
    match hit.kind.as_str() {
        // The only part of a file without a line is what an agent wrote about it.
        "file" if hit.line.is_none() => {
            let file = store.purpose(&format!("file:{}", hit.reference))?;
            hit.title = match file {
                Some(purpose) if purpose.may_be_old => "description, may be old: the file changed since",
                Some(_) => "description",
                None => "folder",
            }
            .into();
        }
        "note" if store.note(hit.reference.parse()?)?.is_some_and(|note| note.status == "stale") => {
            hit.title += ", may be old: the code it is about changed since";
        }
        "error" => {
            let is_open = store.open_errors()?.iter().any(|error| error.id.to_string() == hit.reference);
            hit.title += if is_open { " (open)" } else { " (closed)" };
        }
        _ => {}
    }
    Ok(hit)
}
