//! The files a request in plain words is about, in English or Spanish, when it names none: from what each file and
//! folder is for, the notes about them, what they define, and what was asked when they were changed before.

use anyhow::Result;
use search::{Concept, concepts, words};
use std::collections::{BTreeMap, HashMap, HashSet};
use store::Store;

const MAX_CONCEPTS: usize = 12;
const MAX_FILES: usize = 4;
/// A chat that changed more files than this says little about each of them.
const FEW_FILES: usize = 8;
/// Earlier requests that are read.
const REQUESTS: i64 = 300;
/// A word that more of the files have than one in this many tells nothing.
const COMMON: usize = 4;
/// A request with more words of its own than this is not told by one of them, nor by fewer than one in so many.
const SHORT: usize = 3;
/// How much it says that a word is in each of these.
const PURPOSE: f64 = 3.0;
const NOTE: f64 = 2.2;
const REQUEST: f64 = 2.1;
/// Below this it is only a word of the file, which may be there by chance.
const NAME: f64 = 2.0;
/// What a program read in the file itself. Nobody chose those words to say what the file is for, so they weigh less than
/// any that a person or an agent wrote, and than what was asked before.
const READ: f64 = 2.05;
const DEFINED: f64 = 1.5;
const FOLDER: f64 = 1.5;
const TEXT: f64 = 1.0;
/// Files with less than this part of the best one are only somewhat about it.
const CLOSE: f64 = 0.6;

/// Paths with how sure they are, the best first. Nothing when no file is truly about it. `paths` are those that may
/// be given.
pub fn related(store: &Store, request: &str, paths: &[&str], but: impl Fn(&str) -> bool) -> Result<Vec<(String, f64)>> {
    let asked: Vec<Concept> = concepts(request, MAX_CONCEPTS).into_iter().filter(|concept| !concept.weak && !but(&concept.word)).collect();
    if asked.is_empty() || paths.is_empty() {
        return Ok(Vec::new());
    }
    let known: HashMap<&str, usize> = paths.iter().enumerate().map(|(at, path)| (*path, at)).collect();
    // For each file, the best place where each word was found.
    let mut found: BTreeMap<usize, Vec<f64>> = BTreeMap::new();
    let mut mark = |file: usize, concept: usize, weight: f64| {
        let weights = found.entry(file).or_insert_with(|| vec![0.0; asked.len()]);
        weights[concept] = weights[concept].max(weight);
    };
    let has = |text: &[String]| -> Vec<usize> {
        asked.iter().enumerate().filter(|(_, concept)| text.iter().any(|word| concept.stems.iter().any(|stem| stem.matches(word)))).map(|(at, _)| at).collect()
    };
    for (path, at) in &known {
        let name = path.rsplit('/').next().unwrap_or(path);
        for concept in has(&words(name.rsplit_once('.').map_or(name, |(name, _)| name))) {
            mark(*at, concept, NAME);
        }
        // The name of a folder says what all that is in it is for.
        let folder = path.rsplit('/').nth(1).unwrap_or_default();
        has(&words(folder)).into_iter().for_each(|concept| mark(*at, concept, PURPOSE));
    }
    for purpose in store.purposes()? {
        let is_read = purpose.author == store::AUTOMATIC;
        let text = words(&format!("{} {}", purpose.purpose, purpose.keywords.join(" ")));
        if let Some(at) = purpose.subject.strip_prefix("file:").and_then(|path| known.get(path)) {
            has(&text).into_iter().for_each(|concept| mark(*at, concept, if is_read { READ } else { PURPOSE }));
        } else if let Some(folder) = purpose.subject.strip_prefix("folder:") {
            let told = has(&text);
            if !told.is_empty() {
                for (_, at) in known.iter().filter(|(path, _)| path.rsplit_once('/').is_some_and(|(place, _)| place == folder)) {
                    told.iter().for_each(|concept| mark(*at, *concept, if is_read { TEXT } else { FOLDER }));
                }
            }
        }
    }
    for note in store.notes(Some("current"))? {
        if note.files.len() <= FEW_FILES {
            let told = has(&words(&note.text));
            for at in note.files.iter().filter_map(|file| known.get(file.path.as_str())) {
                told.iter().for_each(|concept| mark(*at, *concept, NOTE));
            }
        }
    }
    for (request, files) in requests(store)? {
        let told = has(&words(&request));
        for at in files.iter().filter_map(|path| known.get(path.as_str())) {
            told.iter().for_each(|concept| mark(*at, *concept, REQUEST));
        }
    }
    for (columns, weight) in [("title", DEFINED), ("body", TEXT)] {
        let mut query = store.conn.prepare_cached(
            "SELECT DISTINCT c.ref FROM chunks_fts JOIN chunks c ON c.id = chunks_fts.rowid WHERE chunks_fts MATCH ?1 AND c.kind = 'file' LIMIT 400",
        )?;
        for (concept, asked) in asked.iter().enumerate() {
            let stems = asked.stems.iter().map(search::Stem::query).collect::<Vec<_>>().join(" OR ");
            for path in query.query_map([format!("{columns} : ({stems})")], |row| row.get::<_, String>(0))? {
                if let Some(at) = known.get(path?.as_str()) {
                    mark(*at, concept, weight);
                }
            }
        }
    }

    // A word that few files have says more. One in too many of them says nothing.
    let spread: Vec<usize> = (0..asked.len()).map(|concept| found.values().filter(|weights| weights[concept] > 0.0).count()).collect();
    let few = (known.len() / COMMON).max(3);
    let worth = |concept: usize| if spread[concept] > few { 0.0 } else { 1.0 / (1.0 + (spread[concept] as f64).ln()) };
    let mut scored: Vec<(usize, f64)> = Vec::new();
    for (file, weights) in &found {
        let told: Vec<f64> = weights.iter().enumerate().map(|(concept, weight)| weight * worth(concept)).filter(|weight| *weight > 0.0).collect();
        let useful = || weights.iter().enumerate().filter(|(concept, _)| worth(*concept) > 0.0).map(|(_, weight)| *weight);
        let is_known = useful().any(|weight| weight > NAME);
        // Without anything written about the file, its name and what it defines have to agree.
        let is_strong = is_known || useful().any(|weight| weight >= NAME) && useful().sum::<f64>() >= NAME + DEFINED;
        // One word is enough only where it says what the file is for, and only in a request with little else in it, or one
        // that begins with it. As the name of a file it may be there by chance.
        let is_sure = is_strong && told.len() > 1 && told.len() * (SHORT + 1) >= asked.len()
            || weights.iter().enumerate().any(|(concept, weight)| {
                let is_subject = asked.len() <= SHORT || concept == 0 && asked.len() <= 2 * SHORT;
                is_subject && *weight >= PURPOSE && worth(concept) > 0.0 && spread[concept] <= 3
            });
        if is_sure {
            scored.push((*file, told.iter().sum()));
        }
    }
    scored.sort_by(|one, other| other.1.total_cmp(&one.1).then_with(|| paths[one.0].cmp(paths[other.0])));
    let best = scored.first().map_or(0.0, |(_, score)| *score);
    scored.retain(|(_, score)| *score >= best * CLOSE);
    // So many alike are the subject of the whole project, not of the request.
    if scored.len() > 2 * MAX_FILES {
        return Ok(Vec::new());
    }
    scored.truncate(MAX_FILES);
    Ok(scored.into_iter().map(|(at, score)| (paths[at].to_owned(), score)).collect())
}

/// What was asked in earlier chats, with the few files that each of them changed.
fn requests(store: &Store) -> Result<Vec<(String, Vec<String>)>> {
    let mut query = store.conn.prepare_cached("SELECT DISTINCT session, path FROM edits WHERE id > (SELECT COALESCE(MAX(id), 0) FROM edits) - 5000")?;
    let mut edited: HashMap<String, HashSet<String>> = HashMap::new();
    for row in query.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))? {
        let (session, path) = row?;
        edited.entry(session).or_default().insert(path);
    }
    let mut query = store.conn.prepare_cached("SELECT substr(body, 1, 2000) FROM events WHERE session = ?1 AND kind = 'prompt' ORDER BY id LIMIT 5")?;
    let mut found = Vec::new();
    for (session, files) in edited.into_iter().filter(|(_, files)| files.len() <= FEW_FILES).take(REQUESTS as usize) {
        let said = query.query_map([&session], |row| row.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?.join("\n");
        found.push((said, files.into_iter().collect()));
    }
    Ok(found)
}
