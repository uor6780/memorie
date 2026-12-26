use crate::text::{Meaning, shorten, words};
use anyhow::Result;
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
};
use store::{Note, Store};

const MAX_NOTES: usize = 500;
const MAX_DOCUMENTS: usize = 2000;
const SKETCH: usize = 128;
const MIN_SKETCH: usize = 20;
const SAME_DOCUMENT: f64 = 0.5;
const SAME_NOTE: f64 = 0.6;
const SAME_TOPIC: f64 = 0.5;
const DOCUMENTS: &[&str] = &["md", "mdx", "markdown", "txt", "rst", "adoc", "org"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    /// duplicate_document, conflicting_notes, duplicate_notes, related_errors or stale_note.
    pub kind: String,
    pub title: String,
    pub detail: String,
    /// Paths, or ids such as 'note:12' and 'error:3'.
    pub refs: Vec<String>,
}

pub(crate) struct Pair {
    pub newer: i64,
    pub older: i64,
    pub conflict: bool,
}

pub fn findings(store: &Store) -> Result<Vec<Finding>> {
    let notes = store.notes(Some("current"))?;
    let by_id: HashMap<i64, &Note> = notes.iter().map(|note| (note.id, note)).collect();
    let mut found = duplicate_documents(store)?;
    let (conflicts, duplicates): (Vec<_>, Vec<_>) =
        note_pairs(&notes).into_iter().partition(|pair| pair.conflict);
    let mut told = Groups::default();
    for pair in conflicts.into_iter().chain(duplicates) {
        let (newer, older) = (by_id[&pair.newer], by_id[&pair.older]);
        if !pair.conflict && !told.join(pair.newer, pair.older) {
            continue;
        }
        let (kind, says) = if pair.conflict {
            ("conflicting_notes", "may contradict each other")
        } else {
            ("duplicate_notes", "say nearly the same")
        };
        let sure = newer.kind == older.kind
            && Meaning::of(&newer.text).same_as(&Meaning::of(&older.text));
        let next = if sure {
            "The Keeper merges them by itself, once a day.".to_owned()
        } else {
            format!(
                "Check which one is true, then save it with memory_learn, in a note that starts with \"Replaces {}:\".",
                note_ref(pair.older)
            )
        };
        found.push(Finding {
            kind: kind.into(),
            title: format!("{} and {} {says}", note_ref(pair.newer), note_ref(pair.older)),
            detail: format!(
                "{} / {} {next}",
                closed(&shorten(&newer.text, 160)),
                closed(&shorten(&older.text, 160))
            ),
            refs: vec![note_ref(pair.newer), note_ref(pair.older)],
        });
    }
    found.extend(related_errors(store)?);
    found.extend(stale_notes(store, &notes)?);
    Ok(found)
}

/// Things already reported as alike, so that five copies make four findings and not ten.
struct Groups<T>(HashMap<T, T>);

impl<T> Default for Groups<T> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<T: Copy + Eq + Hash> Groups<T> {
    fn first(&self, mut item: T) -> T {
        while let Some(next) = self.0.get(&item) {
            item = *next;
        }
        item
    }

    /// Returns false when both were in the same group already.
    fn join(&mut self, left: T, right: T) -> bool {
        let (left, right) = (self.first(left), self.first(right));
        if left != right {
            self.0.insert(right, left);
        }
        left != right
    }
}

fn closed(text: &str) -> String {
    if text.ends_with(['.', '!', '?', '\u{2026}']) {
        text.to_owned()
    } else {
        format!("{text}.")
    }
}

pub(crate) fn note_ref(id: i64) -> String {
    format!("note:{id}")
}

/// `notes` come newest first.
pub(crate) fn note_pairs(notes: &[Note]) -> Vec<Pair> {
    let read: Vec<_> = notes
        .iter()
        .take(MAX_NOTES)
        .map(|note| (note, Meaning::of(&note.text)))
        .collect();
    let mut pairs = Vec::new();
    for (index, (newer, left)) in read.iter().enumerate() {
        for (older, right) in &read[index + 1..] {
            let alike = left.similarity(right);
            if alike < SAME_TOPIC {
                continue;
            }
            let same_file = newer
                .files
                .iter()
                .any(|file| older.files.iter().any(|other| other.path == file.path));
            let opposed = left.may_oppose(right);
            // A task, or a failed attempt next to what worked, contradicts nothing.
            let apart = newer.kind == "todo"
                || older.kind == "todo"
                || (newer.kind == "failed_attempt") != (older.kind == "failed_attempt");
            if (opposed && same_file && !apart) || (!opposed && alike >= SAME_NOTE) {
                pairs.push(Pair {
                    newer: newer.id,
                    older: older.id,
                    conflict: opposed,
                });
            }
        }
    }
    pairs
}

/// Files of a note that are gone, and files that changed after it was written.
pub(crate) fn outdated_files(store: &Store, note: &Note) -> Result<(Vec<String>, Vec<String>)> {
    let (mut gone, mut changed) = (Vec::new(), Vec::new());
    for file in &note.files {
        if is_missing(&store.root, &file.path) {
            gone.push(file.path.clone());
        } else if note.kind == "finding"
            && let Some(row) = store.file(&file.path)?
            && !file.hash.is_empty()
            && !row.hash.is_empty()
            && row.hash != file.hash
        {
            changed.push(file.path.clone());
        }
    }
    Ok((gone, changed))
}

/// A folder that is absent or empty may be a disk that is not mounted, so it says nothing of its files.
fn is_missing(root: &Path, path: &str) -> bool {
    matches!(root.join(path).try_exists(), Ok(false))
        && fs::read_dir(root).is_ok_and(|mut entries| entries.next().is_some())
}

fn stale_notes(store: &Store, current: &[Note]) -> Result<Vec<Finding>> {
    let mut found = Vec::new();
    for note in store.notes(Some("stale"))?.iter().chain(current) {
        let (gone, changed) = outdated_files(store, note)?;
        let id = note_ref(note.id);
        let title = if !changed.is_empty() {
            format!("{id} is older than the file it describes: {}", changed.join(", "))
        } else if !gone.is_empty() && note.status == "current" {
            format!("{id} points to a missing file: {}", gone.join(", "))
        } else {
            // Already marked as old, and there is nothing to check it against.
            continue;
        };
        found.push(Finding {
            kind: "stale_note".into(),
            title,
            detail: format!(
                "{} Check it, then save what is true now with memory_learn, in a note that starts with \"Replaces {id}:\".",
                closed(&shorten(&note.text, 200))
            ),
            refs: std::iter::once(note_ref(note.id))
                .chain(gone)
                .chain(changed)
                .collect(),
        });
    }
    Ok(found)
}

fn related_errors(store: &Store) -> Result<Vec<Finding>> {
    let mut by_path: BTreeMap<String, Vec<_>> = BTreeMap::new();
    for error in store.open_errors()? {
        // An error of another project can end up here, and nobody could fix it from this one.
        if let Some(path) = error.path.clone().filter(|path| !is_missing(&store.root, path)) {
            by_path.entry(path).or_default().push(error);
        }
    }
    Ok(by_path
        .into_iter()
        .filter(|(_, errors)| errors.len() > 1)
        .map(|(path, errors)| Finding {
            kind: "related_errors".into(),
            title: format!("{} open errors in {path} may share a cause", errors.len()),
            detail: format!(
                "{} Run their check: a pass closes them. If they are gone in another way, send their ids to memory_learn as `fixed`.",
                closed(&errors.iter().take(3).map(|error| shorten(&error.message, 100)).collect::<Vec<_>>().join(" / "))
            ),
            refs: std::iter::once(path)
                .chain(errors.iter().map(|error| format!("error:{}", error.id)))
                .collect(),
        })
        .collect())
}

fn duplicate_documents(store: &Store) -> Result<Vec<Finding>> {
    let mut documents = Vec::new();
    let mut bodies = store
        .conn
        .prepare_cached("SELECT body FROM chunks WHERE kind = 'file' AND path = ?1 ORDER BY id")?;
    let files = store.files()?;
    for file in files
        .iter()
        .filter(|file| {
            file.path.rsplit_once('.').is_some_and(|(_, extension)| {
                DOCUMENTS.contains(&extension.to_ascii_lowercase().as_str())
            })
        })
        .take(MAX_DOCUMENTS)
    {
        let body = bodies
            .query_map([&file.path], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .join("\n");
        documents.push((file, sketch(&body)));
    }

    // Only documents with a hash in common are compared.
    let mut holders: HashMap<u64, Vec<usize>> = HashMap::new();
    let mut candidates = BTreeSet::new();
    for (index, (_, sketch)) in documents.iter().enumerate() {
        for hash in sketch {
            let known = holders.entry(*hash).or_default();
            // A sentence found in many documents is boilerplate.
            if known.len() < 20 {
                candidates.extend(known.iter().map(|other| (*other, index)));
                known.push(index);
            }
        }
    }
    let mut found: Vec<(f64, usize, usize)> = candidates
        .into_iter()
        .filter_map(|(left, right)| {
            let ((a, one), (b, two)) = (&documents[left], &documents[right]);
            let score = if !a.hash.is_empty() && a.hash == b.hash {
                1.0
            } else if one.len() < MIN_SKETCH || two.len() < MIN_SKETCH {
                return None;
            } else {
                // Only a sample is compared, so different files are never called identical.
                overlap(one, two).min(0.99)
            };
            (score >= SAME_DOCUMENT).then_some((score, left, right))
        })
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut told = Groups::default();
    found.retain(|(_, left, right)| told.join(*left, *right));
    Ok(found
        .into_iter()
        .map(|(score, left, right)| {
            let (a, b) = (&documents[left].0.path, &documents[right].0.path);
            Finding {
                kind: "duplicate_document".into(),
                title: format!("{a} and {b} overlap"),
                detail: if score == 1.0 {
                    "They have the same text.".to_owned()
                } else {
                    format!("About {:.0}% of their text is the same.", score * 100.0)
                },
                refs: vec![a.clone(), b.clone()],
            }
        })
        .collect())
}

/// The smallest hashes of every run of four words: a fixed-size sample that two texts can compare.
fn sketch(text: &str) -> BTreeSet<u64> {
    let words: Vec<String> = words(text).collect();
    let mut hashes: Vec<u64> = words
        .windows(4)
        .map(|run| {
            let mut hasher = DefaultHasher::new();
            run.hash(&mut hasher);
            hasher.finish()
        })
        .collect();
    hashes.sort_unstable();
    hashes.dedup();
    hashes.truncate(SKETCH);
    hashes.into_iter().collect()
}

fn overlap(left: &BTreeSet<u64>, right: &BTreeSet<u64>) -> f64 {
    let sample: Vec<_> = left.union(right).take(SKETCH).collect();
    let shared = sample
        .iter()
        .filter(|hash| left.contains(hash) && right.contains(hash))
        .count();
    shared as f64 / sample.len().max(1) as f64
}
