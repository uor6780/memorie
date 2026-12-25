//! Compares short texts by the words that carry their meaning.

use std::collections::BTreeSet;

const FILLER: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "been", "by", "do", "does", "for", "has", "have",
    "in", "is", "it", "its", "must", "of", "on", "or", "our", "should", "so", "that", "the", "then",
    "this", "to", "use", "was", "we", "were", "will", "with",
];
const NEGATIONS: &[&str] = &[
    "arent", "avoid", "cannot", "cant", "didnt", "doesnt", "dont", "isnt", "never", "no", "nor",
    "not", "shouldnt", "stop", "wasnt", "without", "wont",
];
const SIDES: &[&str] = &[
    "add", "after", "allow", "always", "before", "deny", "disable", "disabled", "enable",
    "enabled", "false", "off", "remove", "true",
];

/// Words that never change what a sentence says.
const ARTICLES: &[&str] = &["a", "an", "our", "that", "the"];

/// What a text says: its topic, and the words and numbers that can turn its meaning around.
pub struct Meaning {
    /// Every word but the articles, with signs such as those of `C++` or `<`.
    exact: Vec<String>,
    /// Topic words and marks, in order.
    sequence: Vec<String>,
    topic: BTreeSet<String>,
    marks: BTreeSet<String>,
}

impl Meaning {
    pub fn of(text: &str) -> Self {
        let mut sequence = Vec::new();
        let mut topic = BTreeSet::new();
        let mut marks = BTreeSet::new();
        for word in words(text) {
            if NEGATIONS.contains(&word.as_str()) {
                sequence.push("not".to_owned());
                marks.insert("not".to_owned());
            } else if SIDES.contains(&word.as_str()) || word.chars().any(char::is_numeric) {
                sequence.push(word.clone());
                marks.insert(word);
            } else if !FILLER.contains(&word.as_str()) {
                let word = singular(word);
                sequence.push(word.clone());
                topic.insert(word);
            }
        }
        Self {
            exact: exact(text),
            topic,
            sequence,
            marks,
        }
    }

    /// Only case, punctuation, plurals or articles differ, so either can stand for both.
    pub fn same_as(&self, other: &Self) -> bool {
        !self.exact.is_empty() && self.exact == other.exact
    }

    /// Share of topic words in common, from 0 to 1.
    pub fn similarity(&self, other: &Self) -> f64 {
        let shared = self.topic.intersection(&other.topic).count();
        let all = self.topic.len() + other.topic.len() - shared;
        if all == 0 {
            0.0
        } else {
            shared as f64 / all as f64
        }
    }

    /// A negation, number or opposite is in only one of them, or the same words swap places.
    pub fn may_oppose(&self, other: &Self) -> bool {
        self.marks != other.marks
            || (self.topic == other.topic && self.sequence != other.sequence)
    }
}

fn exact(text: &str) -> Vec<String> {
    const CLOSING: &[char] = &[
        '.', ',', ';', ':', '!', '?', '(', ')', '[', ']', '"', '`', '\u{201c}', '\u{201d}',
        '\u{2026}',
    ];
    const OPENING: &[char] =
        &['(', '[', '"', '`', '\u{201c}', '\u{201d}', '\u{a1}', '\u{bf}'];
    text.replace(['\'', '\u{2018}', '\u{2019}'], "")
        .split_whitespace()
        .map(|word| word.trim_start_matches(OPENING).trim_end_matches(CLOSING))
        .filter(|word| !matches!(*word, "" | "-" | "\u{2013}" | "\u{2014}"))
        .map(|word| {
            // Case and a final s matter in paths, options and names such as `-V` or `/api/users`.
            if word.chars().all(char::is_alphabetic) {
                singular(word.to_lowercase())
            } else {
                word.to_owned()
            }
        })
        .filter(|word| !ARTICLES.contains(&word.as_str()))
        .collect()
}

pub(crate) fn words(text: &str) -> impl Iterator<Item = String> {
    text.to_lowercase()
        .replace(['\'', '\u{2019}'], "")
        .split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>()
        .into_iter()
}

fn singular(mut word: String) -> String {
    if word.len() > 3 && word.ends_with('s') && !word.ends_with("ss") {
        word.pop();
    }
    word
}

/// The first `max` characters, with an ellipsis when something was cut.
pub fn shorten(text: &str, max: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let mut cut: String = flat.chars().take(max.saturating_sub(1)).collect();
    cut.push('\u{2026}');
    cut
}
