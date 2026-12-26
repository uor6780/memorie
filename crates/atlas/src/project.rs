//! Everything the views need, read once, with the importance of each file.

use anyhow::Result;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
};
use store::{FileRow, Purpose, Store};

pub struct Folder {
    pub files: usize,
    pub weight: i64,
}

pub struct Project {
    pub files: BTreeMap<String, FileRow>,
    pub folders: BTreeMap<String, Folder>,
    pub purposes: HashMap<String, Purpose>,
    pub links: Vec<(String, String)>,
    pub weights: HashMap<String, i64>,
}

impl Project {
    pub fn load(store: &Store) -> Result<Self> {
        let files: BTreeMap<String, FileRow> =
            store.files()?.into_iter().map(|file| (file.path.clone(), file)).collect();
        let links = store.links()?;
        let mut linked: HashMap<&str, i64> = HashMap::new();
        for (src, dst) in &links {
            *linked.entry(dst).or_default() += 3;
            *linked.entry(src).or_default() += 1;
        }
        let purposes = purposes(store, &files)?;
        let mut weights = HashMap::with_capacity(files.len());
        let mut folders: BTreeMap<String, Folder> = BTreeMap::new();
        for (path, file) in &files {
            let weight = weigh(file, linked.get(path.as_str()).copied().unwrap_or(0));
            weights.insert(path.clone(), weight);
            for folder in parents(path) {
                let entry =
                    folders.entry(folder.to_owned()).or_insert(Folder { files: 0, weight: 0 });
                entry.files += 1;
                entry.weight += weight.max(1);
            }
        }
        Ok(Self { files, folders, purposes, links, weights })
    }

    pub fn purpose(&self, kind: &str, path: &str) -> Option<&Purpose> {
        self.purposes.get(&format!("{kind}:{path}"))
    }

    /// Whether an agent or a person said what it is for. The rest may only have its own words.
    pub fn is_described(&self, kind: &str, path: &str) -> bool {
        self.purpose(kind, path).is_some_and(|purpose| !purpose.automatic)
    }

    /// Files by importance; the described ones count more when `described_first`.
    pub fn ranked(&self, described_first: bool) -> Vec<&FileRow> {
        let mut files: Vec<&FileRow> = self.files.values().collect();
        files.sort_by_cached_key(|file| {
            let bonus = match described_first && self.is_described("file", &file.path) {
                true => 40,
                false => 0,
            };
            (Reverse(self.weights[&file.path] + bonus), file.path.clone())
        });
        files
    }

    /// The exact spelling of a known file or folder, ignoring case when only one matches.
    pub fn spelling(&self, path: &str) -> Option<String> {
        if self.files.contains_key(path) || self.folders.contains_key(path) {
            return Some(path.to_owned());
        }
        let lower = path.to_lowercase();
        let mut same = self
            .files
            .keys()
            .chain(self.folders.keys())
            .filter(|known| known.to_lowercase() == lower);
        same.next().filter(|_| same.next().is_none()).cloned()
    }

    pub fn closest(&self, path: &str) -> Vec<&str> {
        let wanted = path.to_lowercase();
        let name = wanted.rsplit('/').next().unwrap_or_default().to_owned();
        let mut found: Vec<(f64, &str)> = self
            .files
            .keys()
            .chain(self.folders.keys())
            .map(|known| {
                let lower = known.to_lowercase();
                let known_name = lower.rsplit('/').next().unwrap_or_default();
                (likeness(&name, known_name) * 2.0 + likeness(&wanted, &lower), known.as_str())
            })
            .filter(|(score, _)| *score > 1.2)
            .collect();
        found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)));
        found.into_iter().take(3).map(|(_, known)| known).collect()
    }
}

/// The same as `Store::purposes`, whose join is too slow for every file of a big project.
fn purposes(store: &Store, files: &BTreeMap<String, FileRow>) -> Result<HashMap<String, Purpose>> {
    let mut query = store
        .conn
        .prepare_cached("SELECT subject, purpose, keywords, author, ts, hash FROM purposes")?;
    let mut rows = query.query([])?;
    let mut found = HashMap::new();
    while let Some(row) = rows.next()? {
        let subject: String = row.get(0)?;
        let hash: String = row.get(5)?;
        let now = subject.strip_prefix("file:").and_then(|path| files.get(path)).map(|file| &file.hash);
        let purpose = Purpose {
            purpose: row.get(1)?,
            keywords: row.get::<_, String>(2)?.split(", ").filter(|word| !word.is_empty()).map(str::to_owned).collect(),
            author: row.get(3)?,
            ts: row.get(4)?,
            may_be_old: !hash.is_empty() && now != Some(&hash),
            hash,
            subject: subject.clone(),
            automatic: false,
        };
        found.insert(subject, purpose);
    }
    for purpose in store.found_purposes()? {
        found.entry(purpose.subject.clone()).or_insert(purpose);
    }
    Ok(found)
}

/// Folders that contain `path`, innermost first.
pub fn parents(path: &str) -> impl Iterator<Item = &str> {
    path.rmatch_indices('/').map(|(at, _)| &path[..at])
}

/// Share of letter pairs in common, from 0 to 1.
fn likeness(a: &str, b: &str) -> f64 {
    let pairs = |text: &str| -> Vec<(char, char)> { text.chars().zip(text.chars().skip(1)).collect() };
    let (a, mut b) = (pairs(a), pairs(b));
    let total = a.len() + b.len();
    if total == 0 {
        return 0.0;
    }
    let mut same = 0;
    for pair in &a {
        if let Some(at) = b.iter().position(|other| other == pair) {
            b.swap_remove(at);
            same += 1;
        }
    }
    2.0 * f64::from(same) / total as f64
}

pub(crate) fn weigh(file: &FileRow, links: i64) -> i64 {
    let path = file.path.to_lowercase();
    let name = path.rsplit('/').next().unwrap_or_default();
    let stem = name.split('.').next().unwrap_or_default();
    let depth = path.matches('/').count() as i64;
    let entry = matches!(stem, "main" | "index" | "app" | "lib" | "server" | "cli" | "mod" | "__init__");
    let size = i64::from(64 - file.tokens.max(1).leading_zeros());
    let mut weight = links.min(40) + (file.edits * 2).min(20) + size + if entry { 8 } else { 0 } - depth;
    if stem == "readme" && depth == 0 {
        weight += 12;
    }
    let part = |names: &[&str]| path.split('/').any(|part| names.contains(&part));
    let extension = name.rsplit('.').next().unwrap_or_default();
    if part(&["test", "tests", "fixtures", "mocks", "vendor", "examples", "snapshots"])
        || name.contains(".test.")
        || name.contains(".spec.")
    {
        weight /= 3;
    }
    if matches!(extension, "json" | "lock" | "svg" | "csv" | "xml" | "snap" | "txt") || name.contains(".min.") {
        weight /= 4;
    }
    if matches!(extension, "html" | "css" | "scss") {
        weight /= 2;
    }
    weight
}
