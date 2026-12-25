//! Spots a new file that repeats an existing one. Prefers silence to a wrong match.

use crate::{
    Similar,
    rank::{is_doc, is_test},
    terms::{vocabulary, words},
};
use anyhow::Result;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
};
use store::Store;

const SHINGLE: usize = 4;
const MIN_SHINGLES: usize = 30;
const MAX_COMPARED: usize = 200;
const MAX_BYTES: i64 = 200_000;
/// All the text read for one check, so a hook stays fast in projects full of documents.
const MAX_TOTAL_BYTES: usize = 600_000;
/// Two documents that share this many rare words, and little else, say the same in other words.
const MIN_SHARED_WORDS: usize = 12;
/// Words that mark another version of a document, not another subject.
const VERSION: &[&str] = &[
    "final", "new", "old", "copy", "draft", "updated", "revised", "latest", "version", "ver", "rev", "bis",
    "nuevo", "nueva", "viejo", "copia", "borrador", "actualizado", "definitivo", "definitiva",
];
/// Names every folder may have.
const GENERIC: &[&str] = &[
    "readme", "index", "changelog", "license", "notes", "todo", "claude", "agents", "skill", "contributing", "security",
];

/// Endings that mark another version of a file of code. Words such as 'version' or 'latest' may be its subject.
const COPY: &[&str] = &[
    "new", "old", "copy", "final", "updated", "revised", "draft", "backup", "bak", "fixed", "improved", "nuevo", "nueva", "viejo",
    "vieja", "copia", "mejorado", "mejorada",
];
/// Names whose number is part of the word.
const NUMBERED: &[&str] = &[
    "base32", "base64", "utf8", "utf16", "md5", "mp3", "mp4", "http2", "http3", "oauth2", "ipv4", "ipv6", "sha1", "sha2", "s3", "ec2", "h2",
];

/// The file in the same folder that `path` is another version of, by its name: cart.js for cart2.js, cart-new.js,
/// cart_v2.js, 'cart copy.js' or cartNew.js.
pub fn original(root: &Path, path: &str) -> Option<String> {
    let (folder, name) = path.rsplit_once('/').map_or(("", path), |(folder, name)| (folder, name));
    let (stem, extension) = name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty())?;
    let mut left = stem;
    while let Some(shorter) = without_ending(left) {
        let slash = if folder.is_empty() { "" } else { "/" };
        let found = format!("{folder}{slash}{shorter}.{extension}");
        if root.join(&found).is_file() {
            return Some(found);
        }
        left = shorter;
    }
    None
}

/// The name without its last mark of a version, if it has one.
fn without_ending(name: &str) -> Option<&str> {
    let is_gap = |letter: char| " -_.()".contains(letter);
    let name = name.trim_end_matches(is_gap);
    let lower = name.to_ascii_lowercase();
    let tidy = |rest: &str| name.get(..rest.len()).map(|rest| rest.trim_end_matches(is_gap)).filter(|rest| !rest.is_empty());
    let without_number = lower.trim_end_matches(|letter: char| letter.is_ascii_digit());
    if without_number.len() < lower.len() {
        if lower.len() - without_number.len() > 2 || NUMBERED.iter().any(|word| lower.ends_with(word)) {
            return None;
        }
        let marked = ["version", "ver", "v"].iter().find_map(|mark| {
            let rest = without_number.trim_end_matches(is_gap).strip_suffix(mark)?;
            starts_word(name, rest.len()).then_some(rest)
        });
        return tidy(marked.unwrap_or(without_number));
    }
    let rest = COPY.iter().filter_map(|word| lower.strip_suffix(word)).find(|rest| starts_word(name, rest.len()))?;
    tidy(rest)
}

/// Whether a word starts at `at`: after a separator, or as in cartNew.
fn starts_word(name: &str, at: usize) -> bool {
    let (Some(before), Some(after)) = (name[..at].chars().last(), name[at..].chars().next()) else { return false };
    !before.is_alphanumeric() || (after.is_uppercase() && !before.is_uppercase())
}

/// An existing document that already covers what is about to be written.
pub fn similar(store: &Store, path: &str, content: &str) -> Result<Option<Similar>> {
    let Some(path) = store.rel_path(path.as_ref()) else {
        return Ok(None);
    };
    if store.root.join(&path).exists() {
        return Ok(None);
    }
    let (doc, test) = (is_doc(&path), is_test(&path));
    let extension = extension(&path);
    let wanted = shingles(content);
    let subject = subject(&path);
    let size = content.len() as f64;

    let mut candidates: Vec<(f64, String, bool)> = Vec::new();
    let mut query = store.conn.prepare_cached("SELECT path, size FROM files")?;
    let rows = query.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)))?;
    for row in rows {
        let (other, other_size) = row?;
        let comparable = if doc { is_doc(&other) } else { extension == self::extension(&other) };
        if other == path || !comparable || is_test(&other) != test || other_size > MAX_BYTES {
            continue;
        }
        let same_name = doc && same_subject(&subject, &self::subject(&other));
        let ratio = (other_size as f64 / size.max(1.0)).min(size / (other_size as f64).max(1.0));
        if same_name || (ratio >= if doc { 0.15 } else { 0.6 } && wanted.len() >= MIN_SHINGLES) {
            candidates.push((ratio + f64::from(same_name), other, same_name));
        }
    }
    candidates.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    candidates.truncate(MAX_COMPARED);

    let mut best: Option<Similar> = None;
    let mut read = 0;
    let mut documents: Vec<(String, HashSet<String>)> = Vec::new();
    for (_, other, same_name) in candidates {
        if read > MAX_TOTAL_BYTES {
            break;
        }
        let Ok(text) = fs::read_to_string(store.root.join(&other)) else {
            continue;
        };
        read += text.len();
        if doc {
            documents.push((other.clone(), vocabulary(&text)));
        }
        let known = shingles(&text);
        let shared = wanted.intersection(&known).count() as f64;
        let overlap = shared / (wanted.len() + known.len()).max(1) as f64;
        let equal = shared / ((wanted.len() + known.len()) as f64 - shared).max(1.0);
        let versioned = subject.versioned || self::subject(&other).versioned;
        let folder = |path: &str| path.rsplit_once('/').map(|(dir, _)| dir.to_owned());
        let score = if same_name && versioned && (folder(&other) == folder(&path) || overlap >= 0.05) {
            0.8 + 0.2 * equal
        } else if same_name && equal >= 0.3 {
            0.7 + 0.3 * equal
        } else if wanted.len() >= MIN_SHINGLES && equal >= if doc { 0.6 } else { 0.85 } {
            equal
        } else {
            continue;
        };
        if best.as_ref().is_none_or(|best| score > best.score) {
            best = Some(Similar {
                title: title(&text, &other),
                path: other,
                score,
            });
        }
    }
    Ok(best.or_else(|| retold(store, &vocabulary(content), &documents)))
}

/// The document that says the same in other words: most of its vocabulary, weighted by how rare each word is
/// in the project, is in the new one, and the other way round to a lesser degree.
fn retold(store: &Store, wanted: &HashSet<String>, documents: &[(String, HashSet<String>)]) -> Option<Similar> {
    let mut frequency: HashMap<&str, usize> = HashMap::new();
    for word in documents.iter().flat_map(|(_, words)| words) {
        *frequency.entry(word).or_default() += 1;
    }
    let total = documents.len() as f64 + 1.0;
    // How rare a word is in the rest of the documents; `own` is 1 when the compared one has it.
    let weight = |word: &str, own: usize| {
        let elsewhere = frequency.get(word).copied().unwrap_or(0).saturating_sub(own) as f64;
        (total / (elsewhere + 1.0)).ln().max(0.0) + 0.1
    };
    let (score, path) = documents
        .iter()
        .filter_map(|(path, words)| {
            let shared: Vec<&String> = wanted.intersection(words).collect();
            if shared.len() < MIN_SHARED_WORDS {
                return None;
            }
            let common: f64 = shared.iter().map(|word| weight(word, 1)).sum();
            let old: f64 = words.iter().map(|word| weight(word, 1)).sum();
            let new: f64 = wanted.iter().map(|word| weight(word, usize::from(words.contains(word)))).sum();
            let (most, least) = (common / old.min(new), common / old.max(new));
            (most >= 0.6 && least >= 0.25).then_some((most, path))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))?;
    let text = fs::read_to_string(store.root.join(path)).ok()?;
    Some(Similar { title: title(&text, path), path: path.clone(), score })
}

struct Subject {
    words: BTreeSet<String>,
    versioned: bool,
}

/// What a file name is about: 'plan-final-v2.md' is about 'plan'.
fn subject(path: &str) -> Subject {
    let name = path.rsplit('/').next().unwrap_or(path);
    let name = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let all = words(name);
    let count = all.len();
    let kept: BTreeSet<String> = all
        .into_iter()
        .filter(|word| {
            let number = word.strip_prefix('v').unwrap_or(word);
            !VERSION.contains(&word.as_str()) && !number.chars().all(|letter| letter.is_ascii_digit())
        })
        .collect();
    Subject {
        versioned: kept.len() < count,
        words: kept,
    }
}

fn same_subject(a: &Subject, b: &Subject) -> bool {
    !a.words.is_empty()
        && a.words == b.words
        && !(a.words.len() == 1 && a.words.iter().all(|word| GENERIC.contains(&word.as_str())))
}

fn extension(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').map_or("", |(_, extension)| extension)
}

fn shingles(text: &str) -> HashSet<u64> {
    words(text)
        .windows(SHINGLE)
        .map(|window| {
            let mut hasher = DefaultHasher::new();
            window.hash(&mut hasher);
            hasher.finish()
        })
        .collect()
}

fn title(text: &str, path: &str) -> String {
    text.lines()
        .take(20)
        .find_map(|line| line.strip_prefix("# "))
        .map_or_else(|| path.to_owned(), |title| crate::rank::clip(title, 100))
}
