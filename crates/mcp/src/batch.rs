//! In a batch the word `project` was the project's description, and in every other tool it is a path.

use anyhow::{Context, Result, ensure};
use atlas::is_path;
use serde_json::{Map, Value, json};

/// The arguments of `memory_learn` as `{ project, batch }`, where `project` is only ever a path and the batch keeps
/// the description. Takes a batch without its wrapper, as JSON text, and with the path or the description in either place.
pub fn sort_out(arguments: &Value) -> Result<Value> {
    let mut outer = arguments.as_object().cloned().unwrap_or_default();
    let mut batch = match outer.remove("batch") {
        None | Some(Value::Null) => std::mem::take(&mut outer),
        // Some clients send objects as JSON text.
        Some(Value::String(text)) => serde_json::from_str(&text).context("'batch' is not valid JSON")?,
        Some(Value::Object(batch)) => batch,
        Some(_) => Map::new(),
    };
    let beside = outer.remove("project").filter(|value| !is_blank(value));
    let within = batch.remove("project").filter(|value| !is_blank(value));
    let about = batch.remove("about").filter(|value| !is_blank(value));

    let mut place: Option<Value> = None;
    let mut description = about;
    for value in [beside, within].into_iter().flatten() {
        match value.as_str() {
            Some(text) if !is_path(text) => _ = description.get_or_insert(value),
            Some(_) => {
                ensure!(
                    place.as_ref().is_none_or(|place| *place == value),
                    "two different projects were named; send one, as 'project' beside 'batch'"
                );
                place = Some(value);
            }
            // Older calls send { "purpose": "..." }; anything else is refused where it is read.
            None if value.is_object() => _ = description.get_or_insert(value),
            None => place = Some(value),
        }
    }
    if let Some(value) = description {
        let text = value.get("purpose").unwrap_or(&value).as_str().unwrap_or_default();
        ensure!(!is_path(text), "'about' says in one sentence what the project does; to choose the project, send its path as 'project' beside 'batch'");
        batch.insert("about".into(), value);
    }
    let mut sorted = json!({ "batch": batch });
    if let Some(place) = place {
        sorted["project"] = place;
    }
    Ok(sorted)
}

fn is_blank(value: &Value) -> bool {
    value.is_null() || value.as_str().is_some_and(|text| text.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::sort_out;
    use serde_json::json;

    #[test]
    fn each_word_finds_its_place() {
        let (path, text) = ("/work/shop", "Sells tickets");
        let files = json!([]);
        for (sent, project, about) in [
            (json!({ "batch": { "about": text } }), None, Some(text)),
            (json!({ "batch": { "project": text } }), None, Some(text)),
            (json!({ "project": text, "files": files }), None, Some(text)),
            (json!({ "project": path, "batch": { "files": files } }), Some(path), None),
            (json!({ "batch": { "project": path, "files": files } }), Some(path), None),
            (json!({ "project": path, "files": files }), Some(path), None),
            (json!({ "project": path, "batch": { "project": text } }), Some(path), Some(text)),
            (json!({ "project": path, "batch": { "project": path, "about": text } }), Some(path), Some(text)),
            (json!({ "project": text, "batch": { "project": path } }), Some(path), Some(text)),
            (json!({ "batch": { "project": " ", "about": "" } }), None, None),
        ] {
            let sorted = sort_out(&sent).unwrap();
            assert_eq!(sorted["project"].as_str(), project, "{sent}");
            assert_eq!(sorted["batch"]["about"].as_str(), about, "{sent}");
        }
        for wrong in [
            json!({ "batch": { "about": path } }),
            json!({ "batch": { "project": { "purpose": path } } }),
            json!({ "project": path, "batch": { "project": "/work/other" } }),
        ] {
            assert!(sort_out(&wrong).is_err(), "{wrong}");
        }
    }
}
