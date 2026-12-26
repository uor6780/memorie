//! The records of the shared map: how they are read, cleaned, merged and saved.

use anyhow::{Context, Result, ensure};
use crate::git::Git;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    env,
    path::Path,
};
use store::{FlowStep, NewFlow, NewNote, NewPurpose, NewRelation, RELATION_KINDS, Store, now};

pub const MAX_BYTES: usize = 5 * 1024 * 1024;
const MAX_RECORDS: usize = 20_000;
const FORMAT: u64 = 1;
const MAX_NOTE: usize = 2000;
const MAX_NAME: usize = 80;
const MAX_STEPS: usize = 30;
const MAX_FILES: usize = 100;
const MAX_PATH: usize = 500;
const DAY: i64 = 24 * 3_600_000;
/// How far ahead the clock of another computer may be for its deletions to count.
const SKEW: i64 = 5 * 60_000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    /// purpose, relation, flow or note.
    #[serde(rename = "type")]
    pub sort: String,
    /// The subject of a purpose, the name of a flow, the fingerprint of a note.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub from: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub to: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kind: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub why: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<FlowStep>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub author: String,
    pub updated: i64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
    /// A finding whose file had changed when it was sent.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stale: bool,
}

pub type Map = BTreeMap<String, Record>;

impl Record {
    fn key(&self) -> String {
        match self.sort.as_str() {
            "relation" => format!("relation {}\t{}\t{}", self.from, self.to, self.kind),
            sort => format!("{sort} {}", self.id),
        }
    }

    fn says_the_same(&self, other: &Self) -> bool {
        let bare = |record: &Self| Self { updated: 0, author: String::new(), stale: false, ..record.clone() };
        bare(self) == bare(other)
    }

    /// Newest first; a tie is settled by the content, the same way on every computer.
    fn beats(&self, other: &Self) -> bool {
        let rank = |record: &Self| (record.updated, record.deleted, serde_json::to_string(record).unwrap_or_default());
        rank(self) > rank(other)
    }

    fn tombstone(&self, updated: i64) -> Self {
        Self {
            sort: self.sort.clone(),
            id: self.id.clone(),
            from: self.from.clone(),
            to: self.to.clone(),
            kind: if self.sort == "relation" { self.kind.clone() } else { String::new() },
            updated,
            deleted: true,
            ..Self::default()
        }
    }

    /// Everything that comes in or goes out passes here. `None` when it cannot be part of a map.
    fn checked(mut self, private: &Private) -> Option<Self> {
        let now = now();
        if self.updated <= 0 || self.updated > now + if self.deleted { SKEW } else { DAY } {
            return None;
        }
        // A date ahead of the clock would win over everything said here until then.
        self.updated = self.updated.min(now);
        self.stale &= self.sort == "note";
        if self.deleted {
            self = self.tombstone(self.updated);
        }
        let words = [&self.id, &self.text, &self.why].into_iter().chain(&self.keywords);
        if words.chain(self.steps.iter().map(|step| &step.does)).any(|text| private.is_in(text)) {
            return None;
        }
        self.author = line(&self.author, 200)
            .to_lowercase()
            .chars()
            .filter(|letter| letter.is_alphanumeric() || "-_. ".contains(*letter))
            .take(40)
            .collect();
        self.why = line(&self.why, if self.sort == "note" { MAX_NOTE } else { atlas::MAX_WHY });
        self.keywords = self
            .keywords
            .iter()
            .map(|word| line(&word.replace(',', " "), 40))
            .filter(|word| !word.is_empty())
            .take(12)
            .collect();
        let has_text = match self.sort.as_str() {
            "purpose" => {
                self.text = line(&self.text, atlas::MAX_PURPOSE);
                let path = self.id.strip_prefix("file:").or_else(|| self.id.strip_prefix("folder:"));
                if self.id != "project" && !path.is_some_and(|path| is_inside(path) && !private.is_ignored(path)) {
                    return None;
                }
                !self.text.is_empty()
            }
            "relation" => {
                let is_open = |path: &str| is_inside(path) && !private.is_ignored(path);
                let fits = is_open(&self.from) && is_open(&self.to) && self.from != self.to;
                if !fits || !RELATION_KINDS.contains(&self.kind.as_str()) {
                    return None;
                }
                true
            }
            "flow" => {
                self.id = line(&self.id, MAX_NAME);
                // The other steps may tell what the private one does.
                if self.steps.iter().any(|step| private.is_ignored(&step.path)) {
                    return None;
                }
                self.steps.retain(|step| is_inside(&step.path));
                self.steps.truncate(MAX_STEPS);
                self.steps.iter_mut().for_each(|step| step.does = line(&step.does, atlas::MAX_PURPOSE));
                if self.id.is_empty() {
                    return None;
                }
                !self.steps.is_empty()
            }
            "note" => {
                let had_private = self.files.iter().any(|path| private.is_ignored(path));
                self.files.retain(|path| is_inside(path) && !private.is_ignored(path));
                if had_private && self.files.is_empty() {
                    return None;
                }
                self.files.sort();
                self.files.dedup();
                self.files.truncate(MAX_FILES);
                if self.deleted {
                    let is_id = self.id.len() == 32 && self.id.bytes().all(|byte| byte.is_ascii_hexdigit());
                    return is_id.then_some(self);
                }
                (self.id, self.text) = named(&self.kind, &self.text);
                ["decision", "finding", "failed_attempt", "todo"].contains(&self.kind.as_str()) && !self.text.is_empty()
            }
            _ => return None,
        };
        (self.deleted || has_text).then_some(self)
    }
}

/// The fingerprint of a note and its text as it is shared.
fn named(kind: &str, text: &str) -> (String, String) {
    let text = line(own_text(text), MAX_NOTE);
    (blake3::hash(format!("{kind}\n{text}").as_bytes()).to_hex()[..32].to_owned(), text)
}

fn line(text: &str, max: usize) -> String {
    let text = digest::clean(text).split_whitespace().collect::<Vec<_>>().join(" ");
    text.chars().take(max).collect::<String>().trim_end().to_owned()
}

/// 'Replaces note:12' names an id that only means something in the memory it was written in.
fn own_text(text: &str) -> &str {
    let text = text.trim();
    text.strip_prefix("Replaces note:")
        .map(|rest| rest.trim_start_matches(|letter: char| letter.is_ascii_digit() || " .,:;-".contains(letter)))
        .filter(|rest| !rest.is_empty())
        .unwrap_or(text)
}

/// A clean path relative to the project, spelled the only way Memorie spells it.
fn is_inside(path: &str) -> bool {
    path.len() <= MAX_PATH
        && !path.contains(['\\', '\t', '\n'])
        && !path.contains(':')
        && digest::clean(path) == path
        && path.split('/').all(|part| !matches!(part, "" | "." | "..") && !part.eq_ignore_ascii_case(".git"))
}

/// What never leaves this computer: the folders of the person and the files the repository leaves out.
pub struct Private {
    places: Vec<String>,
    ignored: BTreeSet<String>,
}

impl Private {
    pub fn new(root: &Path) -> Self {
        let mut places = vec![root.to_path_buf()];
        for name in ["HOME", "USERPROFILE"] {
            let home = env::var_os(name).map(std::path::PathBuf::from).filter(|home| home.components().count() > 1);
            places.extend(home.iter().filter_map(|home| home.canonicalize().ok()));
            places.extend(home);
        }
        let places = places.iter().map(|place| place.to_string_lossy().trim_end_matches('/').to_owned()).collect();
        Self { places, ignored: BTreeSet::new() }
    }

    /// The same, and which files of this memory Git is told to leave out.
    pub fn of(store: &Store, git: &Git) -> Result<Self> {
        let mut paths = BTreeSet::new();
        paths.extend(store.all_purposes()?.into_iter().filter_map(|(new, _)| new.subject.split_once(':').map(|(_, path)| path.to_owned())));
        paths.extend(store.all_relations()?.into_iter().flat_map(|(new, _)| [new.src, new.dst]));
        paths.extend(store.all_notes()?.into_iter().flat_map(|(_, _, new, _)| new.files));
        paths.extend(store.all_flows()?.into_iter().flat_map(|(new, _)| new.steps).map(|step| step.path));
        paths.retain(|path| is_inside(path));
        Ok(Self { ignored: git.ignored(&paths)?, ..Self::new(&store.root) })
    }

    fn is_ignored(&self, path: &str) -> bool {
        self.ignored.contains(path)
    }

    pub fn is_in(&self, text: &str) -> bool {
        let starts_there = |mark: &str| {
            text.match_indices(mark).any(|(at, _)| {
                let before = &text[..at];
                before.ends_with("://") || !before.ends_with(|letter: char| letter.is_alphanumeric() || "._-/".contains(letter))
            })
        };
        self.places.iter().any(|place| text.contains(place))
            || text.contains(":\\Users\\")
            || starts_there("/Users/")
            || starts_there("/home/")
    }
}

/// What this memory holds: the records that can be shared, and the names of all there are.
struct Local {
    records: Map,
    /// Notes whose file changed here. They are sent once, and that says nothing about the other copies.
    stale: Map,
    /// Notes that were deleted or replaced here.
    gone: Map,
    present: BTreeSet<String>,
    notes: BTreeMap<String, i64>,
}

fn local(store: &Store, private: &Private) -> Result<Local> {
    let mut found = Local { records: Map::new(), stale: Map::new(), gone: Map::new(), present: BTreeSet::new(), notes: BTreeMap::new() };
    let mut add = |record: Record| {
        found.present.insert(record.key());
        if let Some(record) = record.checked(private) {
            let key = record.key();
            found.present.insert(key.clone());
            found.records.insert(key, record);
        }
    };
    for (new, updated) in store.all_purposes()? {
        add(Record { sort: "purpose".into(), id: new.subject, text: new.purpose, keywords: new.keywords, author: new.author, updated, ..Record::default() });
    }
    for (new, updated) in store.all_relations()? {
        add(Record { sort: "relation".into(), from: new.src, to: new.dst, kind: new.kind, why: new.why, author: new.author, updated, ..Record::default() });
    }
    for (new, updated) in store.all_flows()? {
        add(Record { sort: "flow".into(), id: line(&new.name, MAX_NAME), steps: new.steps, why: new.why.unwrap_or_default(), author: new.author, updated, ..Record::default() });
    }
    for (id, status, new, updated) in store.all_notes()? {
        let record = Record {
            sort: "note".into(),
            id: named(&new.kind, &new.text).0,
            kind: new.kind,
            text: new.text,
            why: new.why.unwrap_or_default(),
            keywords: new.keywords,
            files: new.files,
            author: new.author,
            updated,
            stale: status == "stale",
            ..Record::default()
        };
        let key = record.key();
        if status == "superseded" {
            found.gone.insert(key, record.tombstone(updated));
            continue;
        }
        if status == "current" || !found.notes.contains_key(&key) {
            found.notes.insert(key.clone(), id);
        }
        // One that cannot be shared is still here, so nobody is told that it was deleted.
        found.present.insert(key.clone());
        let Some(record) = record.checked(private) else { continue };
        if status == "current" {
            found.records.insert(key, record);
        } else {
            found.stale.insert(key, record);
        }
    }
    let present = &found.present;
    found.gone.retain(|key, _| !present.contains(key));
    Ok(found)
}

/// What was known after the last time.
pub struct Before<'a> {
    pub map: &'a Map,
    pub held: &'a BTreeSet<String>,
    pub own: &'a Map,
    /// This computer has just joined, and what its memory says is not to be replaced.
    pub joining: bool,
}

pub struct Merged {
    pub map: Map,
    /// The records this memory holds now. One of them that is missing later was deleted here.
    pub held: BTreeSet<String>,
    /// What this memory says in its own way, as it was when it joined.
    pub own: Map,
    pub taken: usize,
}

/// Joins this memory, the map of the last time and the one that has come, and saves here what is newer.
pub fn merge(store: &Store, private: &Private, before: Before, remote: Map) -> Result<Merged> {
    let Before { map: base, held, joining, .. } = before;
    store.atomic(|| {
        let mine = local(store, private)?;
        let said = |key: &str| [&mine.records, &mine.stale, &mine.gone].into_iter().find_map(|found| found.get(key));
        let mut own = before.own.clone();
        // One that was said again here is like any other from then on. Of a deleted note, that it was deleted remains.
        own.retain(|key, old| match said(key) {
            Some(record) if record.deleted => {
                *old = record.clone();
                true
            }
            Some(record) => record.says_the_same(old),
            None => false,
        });
        let mut map = base.clone();
        for (key, mut record) in mine.records.clone() {
            if own.contains_key(&key) {
                continue;
            }
            if let Some(old) = base.get(&key) {
                if old.says_the_same(&record) && !old.stale {
                    continue;
                }
                record.updated = record.updated.max(old.updated + 1);
            }
            map.insert(key, record);
        }
        for (key, record) in &mine.stale {
            if !base.contains_key(key) && !map.contains_key(key) {
                map.insert(key.clone(), record.clone());
            }
        }
        let is_new = mine.present.is_empty() && mine.gone.is_empty();
        // A memory that holds nothing was made again: its owner did not delete every record one by one.
        for key in held.difference(&mine.present).filter(|_| !is_new) {
            if let Some(old) = base.get(key).filter(|old| !old.deleted) {
                map.insert(key.clone(), old.tombstone(now().max(old.updated + 1)));
            }
        }
        for (key, record) in remote {
            if !base.contains_key(&key)
                && let Some(ours) = said(&key).filter(|ours| (joining || ours.deleted) && !ours.says_the_same(&record))
            {
                own.insert(key.clone(), ours.clone());
                map.insert(key, record);
                continue;
            }
            let is_old = base.get(&key).is_some_and(|old| old.says_the_same(&record));
            match map.get_mut(&key) {
                // Taking theirs, date included, keeps two clocks from answering each other for ever.
                // A note that is good for one of them is good.
                Some(mine) if mine.says_the_same(&record) && !mine.stale && record.stale => {
                    mine.updated = mine.updated.max(record.updated + 1);
                }
                Some(mine) if mine.says_the_same(&record) => *mine = record,
                // Only this copy changed it since the last time.
                Some(mine) if is_old => mine.updated = mine.updated.max(record.updated + 1),
                Some(mine) if !record.beats(mine) => {}
                _ => drop(map.insert(key, record)),
            }
        }
        let mut now_held = mine.present.clone();
        let mut taken = 0;
        now_held.retain(|key| !own.contains_key(key));
        for (key, record) in &map {
            if own.contains_key(key) {
                continue;
            }
            let same = match mine.records.get(key) {
                Some(mine) => mine.says_the_same(record),
                None => record.deleted && !mine.present.contains(key),
            };
            // A record that cannot be shared, or a stale note, is the business of this copy.
            let is_own = mine.present.contains(key) && !mine.records.contains_key(key) && !record.deleted;
            if same || is_own || !save(store, record, mine.notes.get(key).copied())? {
                continue;
            }
            taken += 1;
            if record.deleted {
                now_held.remove(key);
            } else {
                now_held.insert(key.clone());
            }
        }
        Ok(Merged { map, held: now_held, own, taken })
    })
}

/// False when it is about files this copy does not have yet.
fn save(store: &Store, record: &Record, note: Option<i64>) -> Result<bool> {
    let Record { id, from, to, kind, text, keywords, updated, .. } = record.clone();
    let author = if record.author.is_empty() { "agent".to_owned() } else { record.author.clone() };
    let why = Some(record.why.clone()).filter(|why| !why.is_empty());
    if !record.deleted && !record.files.iter().chain(record.steps.iter().map(|step| &step.path)).all(|path| store::is_plain_path(path)) {
        return Ok(false);
    }
    let is_here = |path: &str| {
        store.rel_path(Path::new(path)).as_deref() == Some(path) && store.root.join(path).exists()
    };
    match record.sort.as_str() {
        "purpose" if record.deleted => store.drop_purpose(&id)?,
        "purpose" => {
            if id.split_once(':').is_some_and(|(kind, path)| {
                !is_here(path) || (kind == "folder") != store.root.join(path).is_dir()
            }) {
                return Ok(false);
            }
            store.put_purpose(&NewPurpose { subject: id, purpose: text, keywords, author }, updated)?;
        }
        "relation" if record.deleted => store.drop_relation(&from, &to, &kind)?,
        "relation" => {
            if !is_here(&from) || !is_here(&to) {
                return Ok(false);
            }
            store.put_relation(&NewRelation { src: from, dst: to, kind, why: record.why.clone(), author }, updated)?;
        }
        "flow" if record.deleted => store.drop_flow(&id)?,
        "flow" => {
            if !record.steps.iter().any(|step| is_here(&step.path)) {
                return Ok(false);
            }
            store.put_flow(&NewFlow { name: id, steps: record.steps.clone(), why, author }, updated)?;
        }
        _ if record.deleted => {
            if let Some(note) = note {
                store.note_set_status(note, "superseded")?;
            }
        }
        _ => {
            let new = NewNote { kind, text, why, keywords, author, files: record.files.clone(), ..NewNote::default() };
            let id = store.put_note(note, &new, updated)?;
            if record.stale {
                store.note_set_status(id, "stale")?;
            }
        }
    }
    Ok(true)
}

/// Reads a map somebody else wrote. A record that is not right is left out; the others count.
pub fn parse(bytes: &[u8], root: &Path) -> Result<Map> {
    ensure!(bytes.len() <= MAX_BYTES, "the shared map is too large");
    let value: Value = serde_json::from_slice(bytes).context("the shared map is not valid JSON")?;
    let format = value["format"].as_u64().context("the shared map does not say its format")?;
    ensure!(format == FORMAT, "the shared map was made by a newer version of Memorie; update Memorie to use it");
    let private = Private::new(root);
    let mut map = Map::new();
    for value in value["records"].as_array().into_iter().flatten().take(MAX_RECORDS) {
        let Some(record) = Record::deserialize(value).ok().and_then(|record| record.checked(&private)) else { continue };
        let key = record.key();
        if map.get(&key).is_none_or(|old| record.beats(old)) {
            map.insert(key, record);
        }
    }
    Ok(map)
}

/// One record per line and always in the same order, so a change reads well in Git. Also says how many did not fit:
/// the newest ones go first and deletions last, so every computer leaves out the same.
pub fn print(map: &Map) -> Result<(Vec<u8>, usize)> {
    const ENDS: usize = 100;
    let mut lines = Vec::with_capacity(map.len());
    for (at, record) in map.values().enumerate() {
        lines.push((record.deleted, Reverse(record.updated), at, serde_json::to_string(record)?));
    }
    let total: usize = lines.iter().map(|line| line.3.len() + 2).sum();
    let all = lines.len();
    if all > MAX_RECORDS || total + ENDS > MAX_BYTES {
        lines.sort();
        lines.truncate(MAX_RECORDS);
        let mut size = ENDS;
        let fits = lines.iter().take_while(|line| {
            size += line.3.len() + 2;
            size <= MAX_BYTES
        });
        let count = fits.count();
        lines.truncate(count);
        lines.sort_by_key(|line| line.2);
    }
    let left = all - lines.len();
    let lines: Vec<String> = lines.into_iter().map(|line| line.3).collect();
    Ok((format!("{{\n\"format\": {FORMAT},\n\"records\": [\n{}\n]\n}}\n", lines.join(",\n")).into_bytes(), left))
}

/// Such as '4 purposes, 1 link, 2 notes'.
pub fn count(map: &Map) -> String {
    let parts: Vec<String> = [("purpose", "purpose"), ("relation", "link"), ("flow", "flow"), ("note", "note")]
        .iter()
        .filter_map(|(sort, name)| {
            let total = map.values().filter(|record| record.sort == *sort && !record.deleted).count();
            (total > 0).then(|| format!("{total} {name}{}", if total == 1 { "" } else { "s" }))
        })
        .collect();
    if parts.is_empty() { "nothing yet".into() } else { parts.join(", ") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(at: usize, text: &str, deleted: bool) -> Record {
        let updated = 1_700_000_000_000 + i64::try_from(at).unwrap();
        let id = blake3::hash(format!("finding\n{text}").as_bytes()).to_hex()[..32].to_owned();
        let note = Record { sort: "note".into(), id, kind: "finding".into(), text: text.into(), updated, ..Record::default() };
        if deleted { note.tombstone(updated) } else { note }
    }

    fn map(records: impl Iterator<Item = Record>) -> Map {
        records.map(|record| (record.key(), record)).collect()
    }

    #[test]
    fn a_map_with_a_path_of_more_than_one_line_does_not_bring_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("shop");
        std::fs::create_dir(&root).unwrap();
        let store = Store::open_at(&dir.path().join("db/memory.db"), &root).unwrap();
        std::fs::write(root.join("a.py"), "x = 1\n").unwrap();
        for bad in ["b\nFORGED.py", "b\u{2028}FORGED.py"] {
            let step = |path: &str| FlowStep { path: path.into(), does: "sends".into() };
            let flow = Record { sort: "flow".into(), id: "Send".into(), steps: vec![step("a.py"), step(bad)], ..Record::default() };
            let with_file = Record { files: vec![bad.into()], ..note(1, "Sent once", false) };
            let purpose = Record { sort: "purpose".into(), id: format!("file:{bad}"), text: "Sends".into(), ..Record::default() };
            for record in [flow, with_file, purpose] {
                assert!(!save(&store, &record, None).unwrap(), "{record:?}");
            }
        }
        assert!(save(&store, &Record { files: vec!["a.py".into()], ..note(1, "Sent once", false) }, None).unwrap());
    }

    #[test]
    fn a_map_over_the_limit_keeps_the_newest_and_reads_back_the_same() {
        let full = map((0..MAX_RECORDS + 10).map(|at| note(at, &format!("Fact {at}"), at % 4000 == 3999)));
        let (bytes, left) = print(&full).unwrap();
        assert_eq!(left, 10);
        let back = parse(&bytes, Path::new("/nowhere/shop")).unwrap();
        assert_eq!(back.len(), MAX_RECORDS);
        // The five deletions go before any note does, and then the five oldest notes.
        assert!(back.values().all(|record| !record.deleted));
        assert!(!back.contains_key(&note(4, "Fact 4", false).key()) && back.contains_key(&note(5, "Fact 5", false).key()));
        assert_eq!(print(&back).unwrap(), (bytes, 0));
    }

    #[test]
    fn a_map_over_five_megabytes_still_fits() {
        let long = "long ".repeat(390);
        let (bytes, left) = print(&map((0..4000).map(|at| note(at, &format!("{at} {long}"), false)))).unwrap();
        assert!(bytes.len() <= MAX_BYTES && left > 0);
        assert_eq!(parse(&bytes, Path::new("/nowhere/shop")).unwrap().len(), 4000 - left);
    }
}
