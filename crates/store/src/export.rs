use crate::Store;
use anyhow::Result;
use serde_json::{Value, json};

const RECENT_EVENTS: usize = 200;
const PREVIEW_CHARS: usize = 400;

/// Everything the interface shows about a project. Event bodies are cut; `Store::event` has them.
pub fn export(store: &Store) -> Result<Value> {
    let mut events = store.recent_events(None, RECENT_EVENTS)?;
    for event in &mut events {
        if let Some((end, _)) = event.body.char_indices().nth(PREVIEW_CHARS) {
            event.body.truncate(end);
        }
    }
    let name = store.root.file_name().map(|name| name.to_string_lossy());
    Ok(json!({
        "project": {
            "id": crate::project_id(&store.root),
            "name": name,
            "root": store.root.to_string_lossy(),
        },
        "stats": store.stats()?,
        "files": store.files()?,
        "links": store.links()?,
        "purposes": store.purposes()?,
        "relations": store.relations()?,
        "flows": store.flows()?,
        "notes": store.notes(None)?,
        "errors": store.errors(None)?,
        "sessions": store.sessions()?,
        "events": events,
    }))
}
