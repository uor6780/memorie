//! Ranking: BM25 per concept, how many of the rare ones match, and where they match.

use crate::{
    Hit,
    terms::{Concept, Stem, concepts, fold, plain_concepts, words},
};
use anyhow::Result;
use rusqlite::{OptionalExtension, params};
use std::{
    cell::LazyCell,
    collections::{HashMap, HashSet},
};
use store::Store;

const MAX_CONCEPTS: usize = 24;
const MAX_CHARS: usize = 4000;
const CANDIDATES: usize = 48;
const MAX_RESULTS: usize = 24;
/// The rarest words of a prompt are scored in full however common they are.
const ALWAYS_SCORED: usize = 2;
const COMMON_MIN: usize = 300;
const COMMON_STRENGTH: f64 = 0.3;
/// Parts of a file looked at for each result asked for.
const PARTS_PER_RESULT: usize = 4;
/// Words that come right before a name where it is defined.
const DEFINES: &[&str] = &[
    "fn", "function", "func", "def", "class", "struct", "enum", "trait", "interface", "type", "const", "let", "var",
    "static", "module", "mod",
];
/// Longer words that hold a word asked for, at most.
const MAX_INSIDE: usize = 100;
const DAY_MS: f64 = 86_400_000.0;

#[derive(Debug, Clone)]
pub struct Ranked {
    pub hit: Hit,
    pub body: String,
    /// Subject words matched, leaving out words such as 'fix' or 'file'.
    pub matched: usize,
    /// Share of the subject found, weighted by how rare each word is.
    pub coverage: f64,
    /// A subject word appears in the path or the title.
    pub named: bool,
    /// A test that only quotes the words in its body; test data talks about anything.
    pub quoted: bool,
    /// The prompt spells out this path or a name used here.
    pub mentioned: bool,
}

impl Ranked {
    pub fn key(&self) -> String {
        format!("{}:{}", self.hit.kind, self.hit.reference)
    }

    /// The hit with the lines that matched.
    pub fn with_snippet(self, query: &Query) -> Hit {
        let mut hit = self.hit;
        let lines: Vec<String> = match &query.literal {
            Some(literal) => {
                let has = |line: &&str| line.to_lowercase().contains(literal.as_str());
                let first = self.body.lines().position(|line| has(&line)).unwrap_or(0);
                hit.line = hit.line.map(|start| start + first as i64);
                self.body.lines().filter(has).take(3).map(|line| clip(line, 160)).collect()
            }
            None => snippet(&self.body, &query.concepts, 3, 160).into_iter().map(|(_, text)| text).collect(),
        };
        Hit { snippet: lines.join("\n"), ..hit }
    }

    /// Whether this is worth interrupting an agent for.
    pub fn is_confident(&self) -> bool {
        self.mentioned
            || !self.quoted
                && ((self.matched >= 2 && self.coverage >= 0.4)
                    || (self.matched >= 3 && self.coverage >= 0.3)
                    || (self.matched == 1 && self.named && self.coverage >= 0.4)
                    || (self.matched == 1 && self.coverage >= 0.85))
    }
}

#[derive(Default)]
struct Candidate {
    /// Normalised BM25 per concept; 0 when it does not match.
    strength: Vec<f64>,
    joined: bool,
}

pub struct Query {
    pub concepts: Vec<Concept>,
    paths: Vec<String>,
    /// Names from the code, such as find_root or createCharge.
    identifiers: Vec<String>,
    pub wants_tests: bool,
    wants_docs: bool,
    /// Signs with no word to look for, such as '=>', in lowercase.
    literal: Option<String>,
}

impl Query {
    /// For somebody who asked to search: what a prompt would only be noise in still has to be looked for.
    pub fn asked(text: &str) -> Self {
        let mut query = Self::new(text);
        // In 'fn go' the common word is the name; in a sentence it is only grammar.
        let all = plain_concepts(text, MAX_CONCEPTS);
        if !query.concepts.is_empty() && all.len() <= 3 {
            let new = |word: &str| !words(&query.concepts.iter().map(|known| known.word.as_str()).collect::<Vec<_>>().join(" ")).iter().any(|known| known == word);
            let left: Vec<Concept> = all.into_iter().filter(|concept| new(&concept.word)).collect();
            query.concepts.extend(left.into_iter().map(|concept| Concept { weak: true, ..concept }));
        }
        if !query.concepts.is_empty() || !query.paths.is_empty() || !query.identifiers.is_empty() {
            return query;
        }
        let text: String = text.trim().chars().take(MAX_CHARS).collect();
        if text.chars().all(|letter| letter.is_alphanumeric() || letter.is_whitespace()) {
            query.concepts = plain_concepts(&text, MAX_CONCEPTS);
        } else {
            query.literal = Some(text.to_lowercase());
        }
        query
    }

    /// Looks for the words among the signs instead. False when there were no signs to give up.
    pub fn drop_literal(&mut self, text: &str) -> bool {
        self.concepts = plain_concepts(text, MAX_CONCEPTS);
        self.literal.take().is_some() && !self.concepts.is_empty()
    }

    pub fn new(text: &str) -> Self {
        let text: String = text.chars().take(MAX_CHARS).collect();
        let concepts = concepts(&text, MAX_CONCEPTS);
        let paths = text
            .split(|letter: char| letter.is_whitespace() || "`'\"()[]<>,;".contains(letter))
            .map(|part| part.trim_start_matches(['@', '.', '/']).trim_end_matches(['.', ':', '?', '!']))
            .map(|part| part.split(':').next().unwrap_or(part))
            .filter(|part| {
                part.rsplit_once('.').is_some_and(|(stem, extension)| {
                    !stem.is_empty()
                        && (1..=5).contains(&extension.len())
                        && extension.chars().all(|letter| letter.is_ascii_alphanumeric())
                        && extension.starts_with(|letter: char| letter.is_ascii_alphabetic())
                })
            })
            .map(str::to_lowercase)
            .collect();
        let mut identifiers: Vec<String> = text
            .split(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_')
            .map(|part| part.trim_matches('_'))
            .filter(|part| (5..=80).contains(&part.len()) && is_identifier(part))
            .map(str::to_owned)
            .collect();
        identifiers.sort();
        identifiers.dedup();
        identifiers.truncate(8);
        let says = |list: &[&str]| words(&text).iter().any(|word| list.contains(&word.as_str()));
        Self {
            concepts,
            paths,
            identifiers,
            wants_tests: says(&["test", "tests", "spec", "prueba", "pruebas"]),
            wants_docs: says(&["doc", "docs", "documentation", "documentacion", "readme", "plan", "documento"]),
            literal: None,
        }
    }

    fn mentions(&self, path: &str) -> bool {
        let path = path.to_lowercase();
        self.paths
            .iter()
            .any(|name| path == *name || path.strip_suffix(name.as_str()).is_some_and(|rest| rest.ends_with('/')))
    }
}

fn is_identifier(word: &str) -> bool {
    let bytes = word.as_bytes();
    bytes.windows(2).any(|pair| {
        pair[0] == b'_' || (pair[0].is_ascii_lowercase() && pair[1].is_ascii_uppercase())
    })
}

/// 0 when absent, 1 where `name` is used, 2 where it is defined.
fn identifier_use(body: &str, name: &str) -> u8 {
    let part = |letter: char| letter.is_alphanumeric() || letter == '_';
    body.match_indices(name)
        .filter(|(at, _)| !body[..*at].ends_with(part) && !body[at + name.len()..].starts_with(part))
        .map(|(at, _)| {
            let before = body[..at].trim_end_matches(' ').rsplit(|letter: char| !part(letter)).next();
            if before.is_some_and(|word| DEFINES.contains(&word)) { 2 } else { 1 }
        })
        .max()
        .unwrap_or(0)
}

pub fn is_test(path: &str) -> bool {
    words(path)
        .iter()
        .any(|word| matches!(word.as_str(), "test" | "tests" | "spec" | "specs" | "fixtures" | "mocks"))
}

/// Files that hold values more than behaviour; they mention everything and explain little.
fn is_data(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(stem, extension)| {
        matches!(extension, "json" | "csv" | "tsv" | "lock" | "svg" | "snap" | "xml") || stem.ends_with("/data")
    })
}

pub fn is_doc(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, extension)| {
        matches!(
            extension.to_ascii_lowercase().as_str(),
            "md" | "mdx" | "markdown" | "txt" | "rst" | "adoc" | "org"
        )
    })
}

/// Best chunk of each file, note, chat message and error, best first, up to `MAX_RESULTS`. `skip_chat` leaves out one
/// session's messages, which that chat already has.
pub fn rank(store: &Store, query: &Query, skip_chat: Option<&str>) -> Result<Vec<Ranked>> {
    rank_with(store, query, skip_chat, None)
}

/// The same for a search somebody asked for: up to `wanted` results, and it also reads inside words, which takes longer.
pub fn rank_asked(store: &Store, query: &Query, wanted: usize) -> Result<Vec<Ranked>> {
    rank_with(store, query, None, Some(wanted))
}

/// The chunks with a word somewhere the index does not see: 'charge' in createCharge, or the middle of a longer word.
fn inside_words(store: &Store, concepts: &[Concept], frequency: &[usize]) -> Result<Vec<(usize, i64)>> {
    let wanted: Vec<usize> = (0..concepts.len())
        .filter(|&index| !concepts[index].weak && frequency[index] <= COMMON_MIN)
        .filter(|&index| concepts[index].word.chars().count() > 2 || !concepts[index].word.is_ascii())
        .collect();
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    // The words of the index are far fewer than the text, so this stays quick in a big project.
    store.conn.execute_batch("CREATE VIRTUAL TABLE IF NOT EXISTS temp.search_words USING fts5vocab(main, chunks_fts, row)")?;
    let known: Vec<String> = store
        .conn
        .prepare_cached("SELECT term FROM temp.search_words")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut find = store.conn.prepare_cached("SELECT rowid FROM chunks_fts WHERE chunks_fts MATCH ?1 LIMIT 400")?;
    let mut read = store.conn.prepare_cached("SELECT title || ' ' || body FROM chunks WHERE id = ?1")?;
    let mut found = Vec::new();
    for index in wanted {
        let concept = &concepts[index];
        // Read as one of its own words only when the capital says so, as 'rate' is not in 'generate'.
        let mut parts: Vec<(&str, bool)> = concept.stems.iter().filter(|stem| stem.prefix).map(|stem| (stem.text.as_str(), true)).collect();
        if frequency[index] == 0 {
            parts.push((&concept.word, false));
        }
        for (part, by_capital) in parts {
            let holds = |word: &&String| word.find(part).is_some_and(|at| at > 0);
            let query = known.iter().filter(holds).take(MAX_INSIDE).map(|word| format!("\"{word}\"")).collect::<Vec<_>>().join(" OR ");
            if query.is_empty() {
                continue;
            }
            let ids = find.query_map([query], |row| row.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
            for id in ids {
                let fits = !by_capital || {
                    let text: String = read.query_row([id], |row| row.get(0))?;
                    words(&text).iter().any(|word| word.starts_with(part))
                };
                if fits {
                    found.push((index, id));
                }
            }
        }
    }
    Ok(found)
}

fn rank_with(store: &Store, query: &Query, skip_chat: Option<&str>, wanted: Option<usize>) -> Result<Vec<Ranked>> {
    if let Some(literal) = &query.literal {
        return with_literal(store, literal, wanted.unwrap_or(MAX_RESULTS));
    }
    let max = wanted.unwrap_or(MAX_RESULTS);
    let concepts = &query.concepts;
    if concepts.is_empty() && query.paths.is_empty() && query.identifiers.is_empty() {
        return Ok(Vec::new());
    }
    let mut candidates: HashMap<i64, Candidate> = HashMap::new();
    let mut frequency = vec![0usize; concepts.len()];
    let total: f64 = store
        .conn
        .prepare_cached("SELECT count(*) FROM chunks")?
        .query_row([], |row| row.get::<_, i64>(0))? as f64;
    let mut find = store.conn.prepare_cached(
        "SELECT rowid, bm25(chunks_fts, 4.0, 3.0, 1.0) FROM chunks_fts WHERE chunks_fts MATCH ?1",
    )?;
    let mut list = store.conn.prepare_cached("SELECT rowid FROM chunks_fts WHERE chunks_fts MATCH ?1")?;
    let expressions: Vec<String> = concepts
        .iter()
        .map(|concept| concept.stems.iter().map(Stem::query).collect::<Vec<_>>().join(" OR "))
        .collect();
    let found: Vec<Vec<i64>> = expressions
        .iter()
        .map(|expression| list.query_map([expression], |row| row.get(0))?.collect())
        .collect::<rusqlite::Result<_>>()?;
    for (count, found) in frequency.iter_mut().zip(&found) {
        *count = found.len();
    }
    // Scoring a word that is almost everywhere is slow and says little, unless there is nothing rarer.
    let mut rarest: Vec<usize> = (0..concepts.len()).filter(|&index| frequency[index] > 0).collect();
    rarest.sort_by_key(|&index| (concepts[index].weak, frequency[index]));
    rarest.truncate(ALWAYS_SCORED);
    let common = COMMON_MIN.max(total as usize / 10);
    for (index, expression) in expressions.iter().enumerate() {
        let mut add = |id: i64, strength: f64| {
            candidates
                .entry(id)
                .or_insert_with(|| Candidate { strength: vec![0.0; concepts.len()], ..Default::default() })
                .strength[index] = strength;
        };
        if frequency[index] > common && !rarest.contains(&index) {
            found[index].iter().for_each(|id| add(*id, COMMON_STRENGTH));
            continue;
        }
        let scored: Vec<(i64, f64)> = find
            .query_map([expression], |row| Ok((row.get(0)?, -row.get::<_, f64>(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let best = scored.iter().map(|(_, strength)| *strength).fold(f64::MIN_POSITIVE, f64::max);
        for (id, strength) in scored {
            add(id, (strength / best).max(0.05));
        }
    }
    // 'create charge' should also find createCharge, which the index keeps as one word.
    let pairs = concepts.windows(2).map(|pair| format!("\"{}{}\"*", pair[0].word, pair[1].word));
    let names = query.identifiers.iter().map(|name| format!("\"{}\"", name.to_lowercase()));
    for joined in pairs.chain(names) {
        let mut rows = find.query([joined])?;
        while let Some(row) = rows.next()? {
            let candidate = candidates.entry(row.get(0)?).or_insert_with(|| Candidate {
                strength: vec![0.0; concepts.len()],
                ..Default::default()
            });
            candidate.joined = true;
        }
    }

    if wanted.is_some() {
        let mut more = vec![HashSet::new(); concepts.len()];
        for (index, id) in inside_words(store, concepts, &frequency)? {
            let candidate = candidates
                .entry(id)
                .or_insert_with(|| Candidate { strength: vec![0.0; concepts.len()], ..Default::default() });
            if candidate.strength[index] == 0.0 {
                candidate.strength[index] = COMMON_STRENGTH;
                more[index].insert(id);
            }
        }
        for (count, more) in frequency.iter_mut().zip(more) {
            *count += more.len();
        }
    }

    let rarity = |count: usize| {
        let count = count as f64;
        (1.0 + (total - count + 0.5).max(0.5) / (count + 0.5)).ln()
    };
    // A word the project never uses casts some doubt, but less than one it uses elsewhere.
    let unknown = 0.35 * frequency.iter().filter(|&&count| count > 0).map(|&count| rarity(count)).fold(0.0, f64::max);
    let weights: Vec<f64> = concepts
        .iter()
        .zip(&frequency)
        .map(|(concept, &count)| {
            let rarity = if count == 0 { unknown } else { rarity(count) };
            if concept.weak { rarity * 0.2 } else { rarity }
        })
        .collect();
    let subject: f64 = weights
        .iter()
        .zip(concepts)
        .filter(|(_, concept)| !concept.weak)
        .map(|(weight, _)| weight)
        .sum();

    let mut mentioned: Vec<i64> = Vec::new();
    if !query.paths.is_empty() {
        let mut paths = store.conn.prepare_cached("SELECT path FROM files")?;
        let paths = paths
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut first = store
            .conn
            .prepare_cached("SELECT id FROM chunks WHERE kind = 'file' AND ref = ?1 ORDER BY id")?;
        for path in paths.into_iter().filter(|path| query.mentions(path)).take(5) {
            for id in first.query_map([&path], |row| row.get::<_, i64>(0))? {
                mentioned.push(id?);
            }
        }
    }

    let chats = store
        .conn
        .prepare_cached("SELECT id FROM chunks WHERE kind = 'chat'")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<HashSet<i64>>>()?;
    let mut order: Vec<(f64, i64)> = candidates
        .iter()
        .map(|(id, candidate)| {
            let score: f64 = candidate
                .strength
                .iter()
                .zip(&weights)
                .filter(|(strength, _)| **strength > 0.0)
                .map(|(strength, weight)| weight * (0.6 + 0.4 * strength))
                .sum();
            let score = if chats.contains(id) { score * 0.6 } else { score };
            (score + 4.0 * f64::from(candidate.joined), *id)
        })
        .collect();
    order.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    order.truncate(CANDIDATES.max(max.saturating_mul(PARTS_PER_RESULT)));
    for id in &mentioned {
        if !order.iter().any(|(_, known)| known == id) {
            order.push((0.0, *id));
        }
        candidates.entry(*id).or_insert_with(|| Candidate {
            strength: vec![0.0; concepts.len()],
            joined: false,
        });
    }

    let now = store::now() as f64;
    let mut load = store
        .conn
        .prepare_cached("SELECT path, title, line_start, body, kind, ref FROM chunks WHERE id = ?1")?;
    let mut best: HashMap<(String, String), (Ranked, Vec<bool>)> = HashMap::new();
    for (_, id) in order {
        let candidate = &candidates[&id];
        let hit = load.query_row([id], |row| {
            Ok(Hit {
                path: row.get(0)?,
                title: row.get(1)?,
                line: row.get(2)?,
                snippet: row.get(3)?,
                kind: row.get(4)?,
                reference: row.get(5)?,
                score: 0.0,
            })
        })?;
        let Hit { path, title, line, snippet: body, kind, reference, .. } = hit;
        let Some(factor) = trust(store, &kind, &reference, skip_chat, now)? else {
            continue;
        };
        let path_words = path.as_deref().map(words).unwrap_or_default();
        let title_words = words(&title);
        let body_words = LazyCell::new(|| words(&body));
        let mut hits = vec![false; concepts.len()];
        let (mut score, mut covered, mut matched, mut named) = (0.0, 0.0, 0, false);
        for (index, concept) in concepts.iter().enumerate() {
            let contains =
                |list: &[String]| concept.stems.iter().any(|stem| list.iter().any(|word| stem.matches(word)));
            let (in_path, in_title) = (contains(&path_words), contains(&title_words));
            let strength = candidate.strength[index];
            if strength == 0.0 && !in_path && !in_title && !contains(body_words.as_slice()) {
                continue;
            }
            hits[index] = true;
            score += weights[index]
                * (0.5 + 0.4 * strength + 0.45 * f64::from(in_path) + 0.35 * f64::from(in_title));
            if !concept.weak {
                covered += weights[index];
                matched += 1;
                named |= in_path || in_title;
            }
        }
        let coverage = if subject > 0.0 { covered / subject } else { 0.0 };
        let is_file = kind == "file";
        let is_mentioned = is_file && path.as_deref().is_some_and(|path| query.mentions(path));
        let used = query.identifiers.iter().map(|name| identifier_use(&body, name)).max().unwrap_or(0);
        if hits.iter().all(|hit| !hit) && !is_mentioned && used == 0 {
            continue;
        }
        score *= (0.5 + 0.5 * coverage) * factor;
        if let Some(path) = path.as_deref().filter(|_| is_file) {
            if is_test(path) != query.wants_tests {
                score *= if query.wants_tests { 0.9 } else { 0.7 };
            }
            if is_data(path) {
                score *= 0.7;
            }
            if is_doc(path) && !query.wants_docs {
                score *= 0.85;
            }
        }
        if is_mentioned {
            score += 20.0;
        }
        score += [0.0, 4.0, 10.0][usize::from(used)] * factor;
        let quoted = is_file && !named && !query.wants_tests && path.as_deref().is_some_and(is_test);
        let key = (kind.clone(), reference.clone());
        let ranked = Ranked {
            hit: Hit {
                kind,
                reference,
                path,
                title,
                line,
                snippet: String::new(),
                score,
            },
            body,
            matched,
            coverage,
            named,
            quoted,
            mentioned: is_mentioned || used > 0,
        };
        match best.get_mut(&key) {
            None => {
                best.insert(key, (ranked, hits));
            }
            Some((known, seen)) => {
                // What other parts of the same file add to its best part.
                let extra: f64 = (0..hits.len())
                    .filter(|&index| hits[index] && !seen[index])
                    .map(|index| weights[index] * 0.25)
                    .sum();
                if ranked.hit.score > known.hit.score {
                    *known = ranked;
                    *seen = hits;
                } else {
                    known.hit.score += extra * factor;
                    for (seen, hit) in seen.iter_mut().zip(&hits) {
                        *seen |= hit;
                    }
                }
            }
        }
    }
    let mut ranked: Vec<Ranked> = best.into_values().map(|(ranked, _)| ranked).collect();
    ranked.sort_by(|a, b| {
        b.hit
            .score
            .total_cmp(&a.hit.score)
            .then_with(|| a.hit.reference.cmp(&b.hit.reference))
    });
    ranked.truncate(max);
    Ok(ranked)
}

/// The first part of each file, note or error with these signs in it, as they are.
fn with_literal(store: &Store, literal: &str, max: usize) -> Result<Vec<Ranked>> {
    let mut find = store.conn.prepare_cached(
        "SELECT path, title, line_start, body, kind, ref FROM chunks WHERE kind <> 'chat' AND instr(lower(body), ?1) ORDER BY id",
    )?;
    let now = store::now() as f64;
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    let mut rows = find.query([literal])?;
    while let Some(row) = rows.next()? {
        let hit = Hit {
            path: row.get(0)?,
            title: row.get(1)?,
            line: row.get(2)?,
            snippet: String::new(),
            kind: row.get(4)?,
            reference: row.get(5)?,
            score: 1.0,
        };
        if !seen.insert((hit.kind.clone(), hit.reference.clone())) || trust(store, &hit.kind, &hit.reference, None, now)?.is_none() {
            continue;
        }
        found.push(Ranked { hit, body: row.get(3)?, matched: 1, coverage: 1.0, named: false, quoted: false, mentioned: false });
        if found.len() == max {
            break;
        }
    }
    Ok(found)
}

/// Whether a path is in this project. A command run in another folder leaves errors about files that are not here.
pub fn is_here(store: &Store, path: &str) -> Result<bool> {
    Ok(store.root.join(path).exists() || store.file(path)?.is_some())
}

/// How much an item counts for its kind, state and age. `None` hides it.
fn trust(
    store: &Store,
    kind: &str,
    id: &str,
    skip_chat: Option<&str>,
    now: f64,
) -> Result<Option<f64>> {
    let fresh = |ts: Option<i64>| {
        ts.map_or(0.0, |ts| 0.15 / (1.0 + ((now - ts as f64) / DAY_MS).max(0.0) / 3.0))
    };
    let conn = &store.conn;
    let factor = match kind {
        "file" => {
            let changed: Option<i64> = conn
                .prepare_cached("SELECT max(last_change_ts) FROM files WHERE path = ?1")?
                .query_row([id], |row| row.get(0))?;
            Some(1.0 + fresh(changed))
        }
        "note" => {
            // The store leaves out the notes about files that are all gone.
            store.note(id.parse()?)?.and_then(|note| match note.status.as_str() {
                "current" => Some(1.15 + fresh(Some(note.ts))),
                "stale" => Some(0.7),
                _ => None,
            })
        }
        "error" => {
            let row: Option<(String, Option<String>)> = conn
                .prepare_cached("SELECT status, path FROM errors WHERE id = ?1")?
                .query_row([id], |row| Ok((row.get(0)?, row.get(1)?)))
                .optional()?;
            match row {
                Some((status, path)) if store.is_live_error(id.parse()?)? && path.as_deref().map_or(Ok(true), |path| is_here(store, path))? => {
                    Some(if status == "open" { 1.2 } else { 0.6 })
                }
                _ => None,
            }
        }
        _ => {
            let own = match skip_chat {
                Some(session) => conn
                    .prepare_cached("SELECT 1 FROM events WHERE id = ?1 AND session = ?2")?
                    .exists(params![id, session])?,
                None => false,
            };
            (!own).then_some(0.6)
        }
    };
    Ok(factor)
}

/// The lines that say most about the concepts, in order, with their offset in `body`.
pub fn snippet(body: &str, concepts: &[Concept], max: usize, width: usize) -> Vec<(usize, String)> {
    let mut lines: Vec<(f64, usize, &str)> = body
        .lines()
        .enumerate()
        .filter(|(_, line)| line.chars().filter(|letter| letter.is_alphanumeric()).count() > 2)
        .map(|(index, line)| {
            let line_words = words(line);
            let lower = LazyCell::new(|| fold(line).to_lowercase());
            let score: f64 = concepts
                .iter()
                .map(|concept| {
                    if concept.stems.iter().any(|stem| line_words.iter().any(|word| stem.matches(word))) {
                        if concept.weak { 0.3 } else { 1.0 }
                    } else if concept.word.len() > 2 && lower.contains(&concept.word) {
                        0.2
                    } else {
                        0.0
                    }
                })
                .sum();
            (score, index, line)
        })
        .collect();
    lines.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let any = lines.first().is_some_and(|line| line.0 > 0.0);
    let mut chosen: Vec<_> = lines
        .into_iter()
        .filter(|line| line.0 > 0.0 || !any)
        .take(if any { max } else { 1 })
        .map(|(_, index, line)| (index, clip(line, width)))
        .collect();
    chosen.sort_by_key(|line| line.0);
    chosen
}

/// One line of at most `max` characters.
pub fn clip(text: &str, max: usize) -> String {
    let mut line = String::new();
    let mut count = 0;
    for word in text.split_whitespace() {
        let length = word.chars().count() + usize::from(!line.is_empty());
        if count + length > max {
            if line.is_empty() {
                line.extend(word.chars().take(max.saturating_sub(3)));
            }
            line.push_str("...");
            return line;
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
        count += length;
    }
    line
}
