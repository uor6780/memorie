//! What an agent may ask for in one call.

use serde::{Deserialize, Deserializer};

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
#[serde(from = "SearchForm")]
pub struct Search {
    pub pattern: String,
    /// A file, a folder or a glob.
    pub path: Option<String>,
    pub context: usize,
    pub literal: bool,
    pub max: Option<usize>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SearchForm {
    Pattern(String),
    Full(FullSearch),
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

impl From<SearchForm> for Search {
    fn from(form: SearchForm) -> Self {
        match form {
            SearchForm::Pattern(pattern) => {
                Self { pattern, path: None, context: 0, literal: false, max: None }
            }
            SearchForm::Full(FullSearch { pattern, path, context, literal, max }) => {
                Self { pattern, path, context, literal, max }
            }
        }
    }
}

/// Agents often send a single item without its list.
fn one_or_many<'de, D: Deserializer<'de>, T: Deserialize<'de>>(from: D) -> Result<Vec<T>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Form<T> {
        Many(Vec<T>),
        One(T),
        Nothing(()),
    }
    Ok(match Form::deserialize(from)? {
        Form::Many(items) => items,
        Form::One(item) => vec![item],
        Form::Nothing(()) => Vec::new(),
    })
}
