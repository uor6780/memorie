//! What an agent may ask for in one call.

use serde::{Deserialize, Deserializer, de::{DeserializeOwned, Error}};
use serde_json::Value;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Request {
    /// `path`, `path:10-80` or `path:10-80,200-`.
    #[serde(deserialize_with = "one_or_many")]
    pub read: Vec<String>,
    /// Files whose definitions or headings are wanted, without their bodies.
    #[serde(deserialize_with = "one_or_many")]
    pub outline: Vec<String>,
    #[serde(deserialize_with = "one_or_many")]
    pub search: Vec<Search>,
    #[serde(deserialize_with = "one_or_many")]
    pub glob: Vec<String>,
    /// `name`, or `Owner::name` / `Owner.name`.
    #[serde(deserialize_with = "one_or_many")]
    pub symbol: Vec<String>,
    /// Questions for the project's memory.
    #[serde(deserialize_with = "one_or_many")]
    pub memory: Vec<String>,
    /// Size of the whole reply, estimated.
    pub max_tokens: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(try_from = "Value")]
pub struct Search {
    pub pattern: String,
    /// A file, a folder or a glob.
    pub path: Option<String>,
    pub context: usize,
    pub literal: bool,
    pub max: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FullSearch {
    pattern: String,
    path: Option<String>,
    #[serde(default)]
    context: usize,
    #[serde(default)]
    literal: bool,
    max: Option<usize>,
}

impl TryFrom<Value> for Search {
    type Error = String;

    // Tried one by one, because an untagged enum does not say what is wrong.
    fn try_from(form: Value) -> Result<Self, String> {
        if let Value::String(pattern) = form {
            return Ok(Self { pattern, path: None, context: 0, literal: false, max: None });
        }
        let FullSearch { pattern, path, context, literal, max } =
            FullSearch::deserialize(form).map_err(|error| format!("a search takes a pattern or {{pattern, path, context}}: {error}"))?;
        Ok(Self { pattern, path, context, literal, max })
    }
}

/// Agents often send a single item without its list.
fn one_or_many<'de, D: Deserializer<'de>, T: DeserializeOwned>(from: D) -> Result<Vec<T>, D::Error> {
    let items = match Value::deserialize(from)? {
        Value::Null => Vec::new(),
        Value::Array(items) => items,
        item => vec![item],
    };
    items.into_iter().map(|item| T::deserialize(item).map_err(D::Error::custom)).collect()
}
