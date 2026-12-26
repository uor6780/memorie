//! The files a request needs, given with the request so that a chat does not spend its first calls looking for them.
//!
//! Told by plain facts: the paths and code names the request writes, the folder its words point to, what
//! that folder's files use, and what the last chat changed. A wrong file is paid again on every call, so
//! nothing is given when these do not agree on something.

use crate::{code, files, made, related::related, work};
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use store::{FileRow, Store};

/// What a file has to score to be given.
const ENOUGH: f64 = 3.0;
/// With less than enough, only its name is given, which saves looking for what else there is.
const RELATED: f64 = 1.5;
/// Not given, but in the command that reads what was left out.
const NEXT: f64 = 2.9;
const NAMED: f64 = 10.0;
/// Above any file the request itself points to: these were only the work of the last chat, in their order.
const FIRST: f64 = 1_000.0;
const DEFINES: f64 = 6.0;
/// Characters of all the files given. They are paid again on every call of the chat, so more than this costs
/// more than the calls it saves. A small project given whole and a file that the request names may pass it.
const MAX_GIVEN: usize = 14_000;
const MAX_NAMED: usize = 20_000;
/// A longer file that the request does not name comes as its outline and the parts spoken of.
const LONG_FILE: usize = 6_000;
/// What one command may print before an agent's own program cuts it.
const ONE_READ: usize = 20_000;
/// A file that uses more others than this joins the project together.
const HUB: usize = 8;
/// Lines of code that show how long they are written in a project.
const MEASURED: usize = 200;
/// Bytes of a file that does little more than start another.
const LAUNCHER: i64 = 1_200;
/// A request that only says to go on is short, whatever it says besides.
const SHORT_REQUEST: usize = 80;
/// How people say it. "Fix the login page" is as short, but it is about something else.
const GO_ON: &[&str] = &[
    "continue", "carry", "go on", "keep going", "keep on", "going", "go ahead", "proceed", "resume", "next", "rest", "finish", "left", "remaining",
    "unfinished", "where were we", "pick up", "sigue", "seguir", "sigamos", "contin", "adelante", "queda", "falta", "termina", "resto", "weiter", "mach fertig",
    "poursui", "reprend", "la suite", "prosegui", "riprendi", "avanti", "prossegu", "verder", "продолж", "дальше", "继续", "繼續", "続け", "続き", "계속",
];
/// Of one definition of a file too long to give whole.
const PART_LINES: usize = 120;
/// Bigger folders are not needed whole.
const SMALL_FOLDER: usize = 16;
/// A bigger file that is only used by those of the request can be looked at when it matters.
const SMALL_FILE: i64 = 4_000;
/// Where the command that runs the tests is written.
const RUNS_TESTS: &[&str] = &["package.json", "Makefile", "makefile", "justfile", "composer.json", "Rakefile"];
const MAX_NAMES: usize = 12;
/// Bytes of all its files: about one answer.
const SMALL_PROJECT: i64 = 12_000;
/// Bytes of its code, when tests and documents make it bigger than that.
const SMALL_CODE: i64 = 16_000;
/// Files given by what the last chat changed.
const MAX_RECENT: usize = 12;
const MAX_TESTS: usize = 3;
const MAX_OUTLINE: usize = 60;
/// Read of the end of a reply or a request.
const LAST_WORDS: usize = 1_000;
/// Room for where a file is cut in two.
const LONGEST_LINE: usize = 1_000;
/// What stands before the name of a definition.
const OPENERS: &[&str] = &[
    "def", "class", "fn", "pub", "function", "func", "async", "export", "default", "const", "let", "var", "static", "struct", "enum", "trait", "impl",
    "interface", "type", "public", "private", "protected", "module", "record", "fun", "val",
];
const MARKS: &[&str] = &["memorie-carry-on", "system-reminder"];
const MAX_LISTED: usize = 40;
/// Words that also name files and folders, but in a request are ordinary speech.
const SPEECH: &[&str] = &[
    "return", "test", "file", "use", "user", "add", "new", "get", "set", "make", "run", "work", "chang", "updat", "pass", "check",
    "data", "code", "project", "main", "index", "next", "step", "all", "the", "and", "for", "with", "that", "this", "from", "into",
    "one", "same", "every", "what", "when", "its", "src", "lib", "app", "doc", "pleas", "should", "must", "how", "are", "you", "your", "was", "were", "been", "can", "could", "would", "will", "have", "has", "had",
    "not", "but", "they", "them", "our", "his", "her", "who", "why", "where", "which", "there", "here", "then", "than", "more", "most", "many", "much", "some",
    "any", "also", "very", "just", "like", "want", "need", "about", "now", "let", "thank", "hello", "good", "only", "does", "did", "write", "writ", "read", "tell",
];

/// The files this request needs, whole or in ranges, in at most `parts` texts of `max_chars` each. Every text
/// ends where a file ends, and the most needed come first. Empty when plain code cannot tell.
pub fn needed(store: &Store, prompt: &str, max_chars: usize, parts: usize) -> Result<Vec<String>> {
    let prompt = Prompt::read(prompt);
    let Choice { files, is_told, is_small, session } = choose(store, &prompt)?;
    // What the last chat changed is a guess, so it may cost half as much.
    let parts = if is_told { parts } else { parts.div_ceil(2) };
    // The words that chose the files may also name one that nobody has made yet.
    let absent = if is_told { absent(store, &prompt)? } else { absent(store, &Prompt::read(&last_words(store, session.as_deref())?))? };
    Ok(write(store, &prompt, &files, is_small, &absent, max_chars, parts))
}

struct Choice {
    /// Paths by how much they are needed.
    files: Vec<(String, f64)>,
    /// The request itself points to them. If not, they are where the last chat was.
    is_told: bool,
    /// All the code of a small project is among them.
    is_small: bool,
    /// The chat whose work goes on.
    session: Option<String>,
}

struct Prompt {
    text: String,
    /// It only says to go on.
    goes_on: bool,
    /// Stems with how often they are said.
    words: HashMap<String, usize>,
    /// The stems said as words and not only in the name of a file. "Do it in api.py" means the api of the main subject.
    spoken: HashSet<String>,
    /// What looks like code: `pay_bill`, `VoucherService`.
    names: BTreeSet<String>,
    /// What looks like a path or a file.
    paths: BTreeSet<String>,
    /// What it asks of generated files and translations.
    asked: made::Asked,
}

impl Prompt {
    fn read(text: &str) -> Self {
        let (mut words, mut spoken, mut names, mut paths) = (HashMap::new(), HashSet::new(), BTreeSet::new(), BTreeSet::new());
        for token in text.split(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '/' | '.' | '-'))) {
            let token = token.trim_matches(|c| matches!(c, '.' | '-' | '/'));
            if token.is_empty() {
                continue;
            }
            let is_file = token.rsplit_once('.').is_some_and(|(stem, extension)| {
                !stem.is_empty() && (1..=5).contains(&extension.len()) && extension.chars().all(char::is_alphanumeric)
            });
            if token.contains('/') || is_file {
                paths.insert(token.to_owned());
            }
            for name in token.split(['/', '.', '-']) {
                let is_code = name.trim_matches('_').contains('_')
                    || name.chars().skip(1).any(char::is_uppercase) && name.chars().any(char::is_lowercase);
                if is_code && name.len() > 3 {
                    names.insert(name.to_owned());
                }
            }
            // The words of a path say where it is, not what the request is about.
            if !token.contains('/') {
                for word in stems(token) {
                    if !is_file {
                        spoken.insert(word.clone());
                    }
                    *words.entry(word).or_default() += 1;
                }
            }
        }
        let said = format!(" {} ", text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" "));
        // Where words are not separated by spaces, they are looked for anywhere.
        let has = |way: &&str| if way.is_ascii() { said.contains(&format!(" {way}")) } else { said.contains(*way) };
        let goes_on = text.chars().count() <= SHORT_REQUEST && GO_ON.iter().any(has);
        Self { text: text.to_owned(), goes_on, words, spoken, names, paths, asked: made::Asked::read(text) }
    }
}

/// The words of a name or a path, without their endings: `redeemed_file` gives `redeem` and `file`.
fn stems(text: &str) -> Vec<String> {
    let mut spaced = String::new();
    let mut before = ' ';
    for letter in text.chars() {
        if letter.is_uppercase() && before.is_lowercase() {
            spaced.push(' ');
        }
        spaced.push(letter);
        before = letter;
    }
    spaced.split(|c: char| !c.is_alphanumeric()).filter(|word| word.chars().count() > 2).map(stem).collect()
}

fn stem(word: &str) -> String {
    let word = word.to_lowercase();
    let cut = |end: &str, new: &str| {
        // "Noted" is not "not".
        let least = if end.len() == 1 { 2 } else { 3 };
        word.strip_suffix(end).filter(|rest| rest.chars().count() > least && !rest.ends_with('s')).map(|rest| format!("{rest}{new}"))
    };
    let base = cut("ies", "y").or_else(|| cut("ing", "")).or_else(|| cut("ed", "")).or_else(|| cut("s", ""));
    let mut base = base.unwrap_or_else(|| word.clone());
    // The watcher lives in `watch`.
    if base.chars().count() > 6 && base.ends_with("er") {
        base.truncate(base.len() - 2);
    }
    if base.chars().count() > 4 && base.ends_with('e') {
        base.pop();
    }
    base
}

fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn is_test(path: &str) -> bool {
    path.split(['/', '.', '_', '-']).any(|part| matches!(part, "test" | "tests" | "spec" | "specs" | "__tests__"))
}

fn choose(store: &Store, prompt: &Prompt) -> Result<Choice> {
    let is_named = |path: &str| prompt.paths.iter().any(|asked| path == asked || path.strip_suffix(asked.as_str()).is_some_and(|rest| rest.ends_with('/')));
    let is_wanted = |path: &str| is_plain_name(path) && (is_named(path) || !prompt.asked.leaves_out(path));
    let files: Vec<FileRow> = store.files()?.into_iter().filter(|file| !file.hash.is_empty() && is_wanted(&file.path)).collect();
    let main = work::main(store, &files, None)?;
    let (session, changed) = main.map_or((None, HashMap::new()), |main| (Some(main.session), main.changed));
    let sizes: HashMap<&str, i64> = files.iter().map(|file| (file.path.as_str(), file.size)).collect();
    let paths: Vec<String> = files.iter().map(|file| file.path.clone()).collect();
    let words: HashMap<&str, HashSet<String>> = paths.iter().map(|path| (path.as_str(), stems(path).into_iter().collect())).collect();
    let mut scores: BTreeMap<&str, f64> = BTreeMap::new();

    let mut topics = topics(prompt, &words, &changed, &sure_places(store, prompt, &paths)?);
    // A folder written in the request leaves no doubt about where its topic lives.
    let asked: Vec<String> = prompt.paths.iter().map(|asked| format!("{asked}/")).filter(|asked| paths.iter().any(|path| path.starts_with(asked.as_str()))).collect();
    // A word that is only the name of a file may be there by chance: said once, or beside a surer sign, it is not followed.
    let is_folder = |word: &String| paths.iter().any(|path| folder(path).split('/').any(|part| stems(part).contains(word)));
    let is_sure = !asked.is_empty() || !prompt.names.is_empty() || !prompt.paths.is_empty();
    // "The README" is the file, also where a folder has that name.
    topics.retain(|(word, _)| word != "readm" && (is_folder(word) || prompt.goes_on || !is_sure && prompt.words[word] > 1));
    let main = if asked.is_empty() { topics.first().map(|(word, _)| word.as_str()) } else { None };
    let home: HashSet<&str> = paths.iter().map(String::as_str).filter(|path| match main {
        Some(main) => !is_test(path) && folder(path).split('/').any(|part| stems(part).iter().any(|word| word == main)),
        None => asked.iter().any(|asked| path.starts_with(asked.as_str())),
    }).collect();
    // All of a small folder; of a big one, what the request speaks of.
    let at_home = if home.len() <= SMALL_FOLDER { 4.0 } else { 1.6 };
    let mentions = |path: &str, except: Option<&str>| {
        // The words of its own name. Those of the folders above are shared with all that is there.
        stems(name(path)).iter().collect::<HashSet<_>>().into_iter()
            // Asking for tests or a README does not ask for every one there is.
            .filter(|word| Some(word.as_str()) != except && !matches!(word.as_str(), "test" | "readm") && prompt.words.contains_key(*word)).count()
    };

    for asked in &prompt.paths {
        let hits: Vec<&str> = paths.iter().map(String::as_str)
            .filter(|path| *path == asked || path.strip_suffix(asked.as_str()).is_some_and(|rest| rest.ends_with('/'))).collect();
        let is_one = hits.len() == 1;
        for hit in hits {
            // `api.py` is the one of the folder the request is about.
            if is_one || hit == asked || home.contains(hit) {
                *scores.entry(hit).or_default() += NAMED;
            }
        }
    }
    // A name with a space in it is found as it is written.
    for path in paths.iter().filter(|path| name(path).contains(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))) && prompt.text.contains(name(path))) {
        *scores.entry(path).or_default() += NAMED;
    }
    if prompt.words.contains_key("readm") {
        for path in paths.iter().filter(|path| name(path).to_lowercase().starts_with("readme") && (home.contains(path.as_str()) || !path.contains('/'))) {
            *scores.entry(path).or_default() += NAMED / 2.0;
        }
    }
    for asked in prompt.names.iter().take(MAX_NAMES) {
        let defined = places(store, asked)?;
        // One that is defined everywhere tells nothing.
        // `macOS` looks like code too, so only a name with '_' is looked for in texts.
        let defined = if defined.is_empty() && asked.contains('_') { mentioned(store, asked)? } else { defined };
        if defined.len() <= 3 {
            for path in &defined {
                if let Some((path, _)) = words.get_key_value(path.as_str()) {
                    *scores.entry(path).or_default() += DEFINES;
                }
            }
        }
    }
    for path in paths.iter().map(String::as_str) {
        let mut score = 0.0;
        if home.contains(path) {
            score += at_home + if is_test(path) { -2.0 } else { 0.0 } + 1.5 * mentions(path, main) as f64;
        } else if let Some(main) = main && words[path].contains(main) {
            // Its tests and settings: those of the parts the request speaks of.
            score += 2.0 + 1.5 * mentions(path, Some(main)) as f64 + if is_test(path) { 0.0 } else { 1.0 };
        }
        for (word, _) in topics.iter().skip(1) {
            if words[path].contains(word) && !is_test(path) {
                let is_it = if defines(store, path, word)? { 2.0 } else { 0.0 };
                let is_said = stems(name(path)).iter().any(|own| own != word && !matches!(own.as_str(), "test" | "readm") && prompt.spoken.contains(own));
                score += 1.6 + if is_said { 1.5 } else { 0.0 } + is_it;
            }
        }
        // A name made of several words of the request is about it, wherever it is.
        if score == 0.0 && name(path).len() < 60 {
            let said: HashSet<String> = stems(name(path)).into_iter().filter(|word| !is_speech(word) && prompt.words.contains_key(word)).collect();
            if said.len() > 1 {
                score += 1.6 * said.len() as f64;
            }
        }
        if score > 0.0 {
            *scores.entry(path).or_default() += score + if changed.contains_key(path) { 0.5 } else { 0.0 };
        }
    }

    // "The total of the order": a word that is all the name of one file, which defines a total. Either alone may be chance.
    if !is_sure && topics.is_empty() {
        let bare = |path: &str| {
            let own = name(path).rsplit_once('.').map_or(name(path), |(own, _)| own);
            // `order_1` is not the order.
            if own.chars().all(char::is_alphabetic) { stems(own) } else { Vec::new() }
        };
        for path in paths.iter().map(String::as_str).filter(|path| !is_test(path) && !is_text(path)) {
            let own = bare(path);
            if let [own] = &own[..]
                && !is_speech(own)
                && prompt.spoken.contains(own)
                && paths.iter().filter(|other| bare(other) == [own.as_str()] && !is_test(other) && !is_text(other)).count() <= 3
                && defines_said(store, prompt, path, own)?
            {
                *scores.entry(path).or_default() += 4.0;
            }
        }
    }

    let links: Vec<(String, String)> = store.links()?;
    let is_use = |source: &str, target: &str| {
        let kind = |path: &str| path.rsplit_once('.').map(|(_, extension)| extension.to_owned());
        !is_text(source) && !is_text(target) && (kind(source) == kind(target) || !name(source).contains('.'))
    };
    // One that joins the whole project together, such as the list of its routes: what it uses says nothing about the request.
    let hubs: HashSet<&str> = {
        let mut uses: HashMap<&str, usize> = HashMap::new();
        for (source, target) in &links {
            if is_use(source, target) {
                *uses.entry(source).or_default() += 1;
            }
        }
        uses.into_iter().filter(|(_, count)| *count > HUB).map(|(path, _)| path).collect()
    };
    let roles: HashSet<&str> = {
        let mut places: HashMap<&str, HashSet<&str>> = HashMap::new();
        for path in paths.iter().filter(|path| !is_test(path) && !folder(path).is_empty()) {
            for word in words[path.as_str()].iter().filter(|word| prompt.words.contains_key(*word) && stems(name(path)).contains(word)) {
                places.entry(word).or_default().insert(folder(path));
            }
        }
        places.into_iter().filter(|(_, places)| places.len() > 2).map(|(word, _)| word).collect()
    };
    // Nothing imports a launcher.
    let used: HashSet<&str> = links.iter().filter(|(source, target)| !is_test(source) && is_use(source, target)).map(|(_, target)| target.as_str()).collect();
    // A launcher only starts the code that a request on its command is about. It often has no extension.
    let launched: Vec<String> = {
        let starts = |path: &str| !used.contains(path) && !hubs.contains(path) && !is_test(path) && !is_text(path) && sizes.get(path).is_some_and(|size| *size <= LAUNCHER) && !RUNS_TESTS.contains(&path);
        let from: HashSet<&str> = scores.iter().filter(|(path, score)| **score >= RELATED && starts(path)).map(|(path, _)| *path).collect();
        let mut found: Vec<String> = links.iter().filter(|(source, _)| from.contains(source.as_str())).map(|(_, target)| target.clone()).collect();
        for path in from {
            found.extend(started(store, path, &paths)?);
        }
        found.retain(|path| !is_text(path) && !is_test(path));
        found
    };
    for path in launched {
        if let Some((path, _)) = words.get_key_value(path.as_str()) {
            scores.entry(path).and_modify(|score| *score = score.max(4.2)).or_insert(4.2);
        }
    }

    // The words of the request are nobody's name: what the project knows about its files tells which ones it means.
    if prompt.names.is_empty() && prompt.paths.is_empty() && scores.values().all(|score| *score < ENOUGH) {
        // To go on is no subject, whatever a file is called.
        let but = |word: &str| prompt.goes_on && GO_ON.iter().any(|way| word.starts_with(way));
        let is_written = |path: &str| files::load(&store.root, path, files::MAX_SEARCHED).is_ok_and(|file| !prompt.asked.leaves_out_text(path, &file.lines));
        let own: Vec<&str> = paths.iter().map(String::as_str).filter(|path| !is_test(path) && (!made::holds_texts(path) || prompt.asked.names_language(path))).collect();
        for (path, score) in related(store, &prompt.text, &own, but)? {
            if let Some((path, _)) = words.get_key_value(path.as_str())
                && is_written(path)
            {
                // Below what the request itself points to: what these use is not brought too.
                scores.insert(path, ENOUGH + 0.5 + score / 1_000.0);
            }
        }
        for path in own.iter().filter(|path| prompt.asked.names_language(path)) {
            scores.insert(path, 5.0);
        }
    }

    // Of a small project the request may ask for something new, and then the code it goes into is all of it.
    let small = small(store, prompt, &sizes, scores.values().any(|score| *score >= ENOUGH))?;
    if small.is_empty() && scores.values().all(|score| *score < ENOUGH) {
        if !prompt.goes_on && !continues(store, prompt, &changed, session.as_deref())? {
            return Ok(Choice { files: Vec::new(), is_told: true, is_small: false, session });
        }
        return Ok(Choice { files: unfinished(store, &paths, &words, &changed, session.as_deref())?, is_told: false, is_small: false, session });
    }
    {
        // What the files to be changed use: agents open it before they write.
        let core: HashSet<&str> = scores.iter().filter(|(path, score)| **score >= 4.0 && !is_test(path)).map(|(path, _)| *path).collect();
        let tests: HashSet<&str> = scores.iter().filter(|(path, score)| **score >= ENOUGH && is_test(path)).map(|(path, _)| *path).collect();
        let beside: HashSet<&str> = scores.iter().filter(|(path, score)| (ENOUGH..4.0).contains(*score) && !is_test(path)).map(|(path, _)| *path).collect();
        // Tests of what is to be changed, for when none was spoken of.
        let mut models: Vec<String> = Vec::new();
        let mut users: HashMap<String, usize> = HashMap::new();
        let mut helpers: HashMap<String, usize> = HashMap::new();
        let mut own: BTreeSet<String> = BTreeSet::new();
        let mut joined: BTreeSet<String> = BTreeSet::new();
        for (source, target) in links.iter().cloned() {
            // Code that names a document or a setting in passing does not use it.
            let is_code = is_use(&source, &target);
            if is_code && core.contains(target.as_str()) && is_test(&source) {
                models.push(source);
                continue;
            }
            if !is_code || core.contains(target.as_str()) {
                continue;
            }
            // Of all that a hub joins, only what the request speaks of. Not by a word that names a file in many places.
            if hubs.contains(source.as_str()) {
                let is_said = stems(&target).iter().any(|word| !is_speech(word) && !roles.contains(word.as_str()) && prompt.spoken.contains(word));
                if is_said && core.contains(source.as_str()) {
                    joined.insert(target);
                }
                continue;
            }
            // Of another subject, only what its files use from their own folder.
            if beside.contains(source.as_str()) && folder(&source) == folder(&target) {
                own.insert(target);
                continue;
            }
            if core.contains(source.as_str()) {
                *users.entry(target).or_default() += 1;
            } else if tests.contains(source.as_str()) {
                *helpers.entry(target).or_default() += 1;
            }
        }
        if joined.len() <= HUB / 2 {
            for (source, target) in links.iter().filter(|(source, target)| joined.contains(source) && is_use(source, target) && folder(source) == folder(target)) {
                own.extend([source.clone(), target.clone()]);
            }
            own.extend(joined);
        }
        // What several of the tests are written with, such as a fake of something the code calls.
        let helpers = helpers.into_iter().filter(|(_, count)| *count > 1).map(|(path, _)| (path, ENOUGH + 0.05));
        for (path, least) in helpers.chain(own.into_iter().map(|path| (path, ENOUGH))) {
            if sizes.get(path.as_str()).is_some_and(|size| *size <= SMALL_FILE)
                && let Some((path, _)) = words.get_key_value(path.as_str())
            {
                scores.entry(path).and_modify(|score| *score = score.max(least)).or_insert(least);
            }
        }
        // What stands beside the files used, and what uses the ones to be changed, by name.
        let mut near: HashMap<&str, usize> = HashMap::new();
        for path in users.keys().filter(|path| !core.contains(path.as_str())) {
            *near.entry(folder(path)).or_default() += 1;
        }
        let mut using: HashMap<&str, Vec<&str>> = HashMap::new();
        for (source, target) in links.iter().filter(|(source, target)| core.contains(target.as_str()) && !is_test(source) && is_use(source, target)) {
            using.entry(target).or_default().push(source);
        }
        let beside_used = paths.iter().map(String::as_str).filter(|path| {
            !folder(path).is_empty() && near.get(folder(path)).is_some_and(|count| *count > 1) && paths.iter().filter(|other| folder(other) == folder(path)).count() <= SMALL_FOLDER
        });
        for path in beside_used.chain(using.into_values().filter(|sources| sources.len() <= 2).flatten()) {
            if let Some((path, _)) = words.get_key_value(path) {
                scores.entry(path).and_modify(|score| *score = score.max(NEXT)).or_insert(NEXT);
            }
        }
        // The tests of what is to be changed, by name: whoever changes it looks for them.
        let mut testing: HashMap<&str, HashSet<&str>> = HashMap::new();
        for (source, target) in links.iter().filter(|(source, target)| is_test(source) && core.contains(target.as_str())) {
            testing.entry(target).or_default().insert(source);
        }
        // Something that every test uses is not what they are about.
        for test in testing.into_values().filter(|tests| tests.len() <= HUB / 2).flatten() {
            if let Some((test, _)) = words.get_key_value(test) {
                scores.entry(test).and_modify(|score| *score = score.max(NEXT)).or_insert(NEXT);
            }
        }
        if prompt.words.contains_key("test") {
            if tests.is_empty() {
                // The one that is about most of it, and then the shortest: enough to see how they are written.
                let about = |path: &String| models.iter().filter(|other| *other == path).count();
                let size = |path: &String| sizes.get(path.as_str()).copied().unwrap_or(i64::MAX);
                let best = models.iter().filter(|path| size(path) <= 2 * SMALL_FILE).max_by_key(|path| (about(path), -size(path), std::cmp::Reverse(*path)));
                // The test with the name of the file to be changed says more than any other, however long it is.
                let own = |path: &str| stems(name(path)).into_iter().filter(|word| word != "test" && word != "spec").collect::<BTreeSet<_>>();
                let main: Vec<BTreeSet<String>> = scores.iter().filter(|(path, score)| **score >= DEFINES && !is_test(path)).map(|(path, _)| own(path)).collect();
                let named = paths.iter().find(|path| is_test(path) && main.contains(&own(path)));
                let best = named.or(best);
                if let Some((path, _)) = best.and_then(|path| words.get_key_value(path.as_str())) {
                    scores.insert(path, ENOUGH + 0.3);
                }
            }
            for path in paths.iter().filter(|path| RUNS_TESTS.contains(&path.as_str()) && sizes[path.as_str()] <= SMALL_FILE) {
                scores.entry(path).and_modify(|score| *score = score.max(ENOUGH)).or_insert(ENOUGH);
            }
        }
        for (path, count) in users {
            let is_small = sizes.get(path.as_str()).is_some_and(|size| *size <= SMALL_FILE);
            if let Some((path, _)) = words.get_key_value(path.as_str())
                && (is_small || scores.contains_key(path))
            {
                *scores.entry(path).or_default() += 3.2 + 0.2 * count.min(5) as f64;
            }
        }
    }
    let is_small = !small.is_empty();
    for path in small {
        scores.entry(path).and_modify(|score| *score = score.max(ENOUGH)).or_insert(ENOUGH);
    }
    let mut chosen: Vec<(String, f64)> = scores.into_iter().filter(|(_, score)| *score >= RELATED).map(|(path, score)| (path.to_owned(), score)).collect();
    chosen.sort_by(|one, other| other.1.total_cmp(&one.1).then_with(|| one.0.cmp(&other.0)));
    // "Now fix the typo in the README" is about nothing else.
    let says = prompt.words.keys().filter(|word| !is_speech(word) && *word != "readm").count();
    // A README and what runs the tests are not where the change goes. It goes most likely where the last chat was.
    let is_source = |path: &str| !is_text(path) && !is_test(path) && !RUNS_TESTS.contains(&path) && sizes.get(path).is_some_and(|size| *size > LAUNCHER);
    if !chosen.iter().any(|(path, score)| *score >= ENOUGH && is_source(path)) && (follows(prompt) && says > 2 || continues(store, prompt, &changed, session.as_deref())?) {
        let mut all = unfinished(store, &paths, &words, &changed, session.as_deref())?;
        if !all.is_empty() {
            chosen.retain(|(path, _)| !all.iter().any(|(other, _)| other == path));
            all.extend(chosen);
            all.sort_by(|one, other| other.1.total_cmp(&one.1).then_with(|| one.0.cmp(&other.0)));
            return Ok(Choice { files: all, is_told: false, is_small, session });
        }
    }
    Ok(Choice { files: chosen, is_told: true, is_small, session })
}

/// Whether a request that points to no file speaks of what the last chat worked on: it says some of its words.
fn continues(store: &Store, prompt: &Prompt, changed: &HashMap<String, i64>, session: Option<&str>) -> Result<bool> {
    if changed.is_empty() {
        return Ok(false);
    }
    let mut known: HashSet<String> = stems(&last_words(store, session)?).into_iter().collect();
    let mut recent: Vec<(&String, &i64)> = changed.iter().collect();
    recent.sort_by(|one, other| other.1.cmp(one.1).then_with(|| one.0.cmp(other.0)));
    let mut query = store.conn.prepare_cached("SELECT body FROM chunks WHERE kind = 'file' AND ref = ?1 LIMIT 40")?;
    for (path, _) in recent.into_iter().take(MAX_RECENT) {
        for body in query.query_map([path], |row| row.get::<_, String>(0))? {
            known.extend(stems(&body?));
        }
    }
    let shared = prompt.words.keys().filter(|word| !is_speech(word) && known.contains(*word)).count();
    Ok(shared > 1 || shared == 1 && follows(prompt))
}

/// "Now the next command" says by itself that something came before.
fn follows(prompt: &Prompt) -> bool {
    let word = |word: &str| stem(word.trim_matches(|c: char| !c.is_alphanumeric()));
    prompt.text.split_whitespace().take(5).any(|said| matches!(word(said).as_str(), "now" | "next" | "also" | "then"))
}

/// The files a launcher names as its language does, by the name of their package: `shop.cli` or `shop/cli`.
fn started(store: &Store, launcher: &str, paths: &[String]) -> Result<Vec<String>> {
    let mut query = store.conn.prepare_cached("SELECT body FROM chunks WHERE kind = 'file' AND ref = ?1 LIMIT 4")?;
    let text = query.query_map([launcher], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?.join("\n");
    let mut found = Vec::new();
    for line in text.lines().filter(|line| ["import", "require", "use ", "from "].iter().any(|word| line.contains(word))) {
        for token in line.split(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | ':'))) {
            let asked = token.replace("::", "/").replace('.', "/");
            let asked = asked.trim_matches(|c| matches!(c, '/' | ':'));
            if asked.len() < 3 {
                continue;
            }
            let is_it = |path: &&String| {
                let bare = path.rsplit_once('.').map_or(path.as_str(), |(bare, _)| bare);
                let bare = ["/__init__", "/index", "/mod", "/lib"].iter().find_map(|end| bare.strip_suffix(end)).unwrap_or(bare);
                path.as_str() != launcher && (bare == asked || bare.strip_suffix(asked).is_some_and(|rest| rest.ends_with('/')))
            };
            let hits: Vec<&String> = paths.iter().filter(is_it).take(2).collect();
            // One that several files answer to tells nothing.
            if let [one] = hits[..] {
                found.push(one.clone());
            }
        }
    }
    Ok(found)
}

/// Whether a file defines something that the request speaks of besides the file's own name.
fn defines_said(store: &Store, prompt: &Prompt, path: &str, own: &str) -> Result<bool> {
    let mut query = store.conn.prepare_cached("SELECT body FROM chunks WHERE kind = 'file' AND ref = ?1")?;
    let bodies = query.query_map([path], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    let lines: Vec<String> = bodies.iter().flat_map(|body| body.lines()).map(str::to_owned).collect();
    Ok(code::definitions(path, &lines).into_iter().any(|at| {
        let named = names_in(&lines[at - 1]).find(|name| !OPENERS.contains(name)).map(stems).unwrap_or_default();
        named.iter().any(|word| word != own && !is_speech(word) && prompt.spoken.contains(word))
    }))
}

/// A name with a line break in it could write lines of its own among ours.
fn is_plain_name(path: &str) -> bool {
    !path.chars().any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')) && digest::visible(path) == path && !MARKS.iter().any(|mark| path.contains(mark))
}

/// Not code: a document, data or settings.
fn is_text(path: &str) -> bool {
    matches!(name(path).rsplit_once('.').map_or("", |(_, kind)| kind), "md" | "txt" | "json" | "yaml" | "yml" | "toml" | "csv" | "tsv" | "jsonl" | "xml" | "html" | "svg" | "rst" | "ini" | "cfg" | "conf" | "lock" | "log" | "sum")
}

/// For a request that only says to go on: what the last chat was changing and what its last words say is left.
fn unfinished(
    store: &Store,
    paths: &[String],
    words: &HashMap<&str, HashSet<String>>,
    changed: &HashMap<String, i64>,
    session: Option<&str>,
) -> Result<Vec<(String, f64)>> {
    let mut recent: Vec<(&str, i64)> = changed.iter().map(|(path, when)| (path.as_str(), *when)).filter(|(path, _)| words.contains_key(path)).collect();
    if recent.is_empty() {
        return Ok(Vec::new());
    }
    recent.sort_by(|one, other| other.1.cmp(&one.1).then_with(|| one.0.cmp(other.0)));
    // One test shows how they are written here. A few more come last, if there is room.
    let mut tests = recent.iter().filter(|(path, _)| is_test(path)).copied().take(MAX_TESTS).collect::<Vec<_>>().into_iter();
    let test = tests.next();
    let more: Vec<&str> = tests.map(|(path, _)| path).collect();
    recent.retain(|(path, _)| !is_test(path));
    recent.truncate(MAX_RECENT);
    recent.extend(test);

    // What is left often repeats what was done in another place, and there it starts from the same files.
    let sources: HashSet<&str> = changed.keys().map(String::as_str).collect();
    let used: HashSet<String> =
        store.links()?.into_iter().filter(|(source, target)| sources.contains(source.as_str()) && !sources.contains(target.as_str())).map(|(_, target)| target).collect();
    let roles: HashSet<&str> = used.iter().map(|path| name(path)).filter(|name| !name.starts_with("__init__")).collect();
    let said = Prompt::read(&last_words(store, session)?);
    let mut left: BTreeSet<&str> = BTreeSet::new();
    for path in paths.iter().map(String::as_str).filter(|path| !is_test(path) && !sources.contains(path)) {
        let is_named = said.paths.iter().any(|asked| path == asked);
        let is_there = stems(name(folder(path))).iter().any(|word| !is_speech(word) && said.words.contains_key(word));
        if is_named || is_there && roles.contains(name(path)) {
            left.insert(path);
        }
    }
    // More places than these are not what is left, but names in passing.
    if left.len() > MAX_RECENT {
        left.clear();
    }
    // The names of the rest of those places, and of where a file is still to be made.
    let made: HashSet<&str> = said.paths.iter().filter(|path| path.contains('/') && !words.contains_key(path.as_str())).map(|path| folder(path)).collect();
    let done: HashSet<&str> = sources.iter().map(|path| folder(path)).collect();
    let places: HashSet<&str> = left.iter().map(|path| folder(path)).filter(|place| !done.contains(place)).collect();
    let given: HashSet<&str> = recent.iter().map(|(path, _)| *path).chain(left.iter().copied()).chain(more.iter().copied()).collect();
    let few = |place: &str| paths.iter().filter(|path| folder(path) == place).count() <= SMALL_FOLDER;
    let named: Vec<&str> = paths.iter().map(String::as_str)
        .filter(|path| (places.contains(folder(path)) || made.contains(folder(path)) && few(folder(path))) && !given.contains(path)).collect();
    let order = recent.iter().map(|(path, _)| *path).chain(left).chain(more);
    let mut chosen: Vec<(String, f64)> = order.enumerate().map(|(at, path)| (path.to_owned(), FIRST + 100.0 - at as f64)).collect();
    chosen.extend(named.into_iter().map(|path| (path.to_owned(), RELATED)));
    Ok(chosen)
}

/// The end of the last reply, where an agent says what is left, and the request before it.
fn last_words(store: &Store, session: Option<&str>) -> Result<String> {
    let mut query = store.conn.prepare_cached(
        "SELECT body FROM events WHERE kind = ?1 AND session = ?2 ORDER BY id DESC LIMIT 1",
    )?;
    let mut text = String::new();
    let Some(session) = session else { return Ok(text) };
    for kind in ["prompt", "reply"] {
        let body = query.query_map([kind, session], |row| row.get::<_, String>(0))?.next().transpose()?.unwrap_or_default();
        let skipped = body.chars().count().saturating_sub(LAST_WORDS);
        text.extend(body.chars().skip(skipped));
        text.push('\n');
    }
    Ok(text)
}

/// What a small project is given besides: all its files, or its code and what its tests are written with. Leaving
/// something out would cost a call and save next to nothing. Nothing when the request is about something else.
fn small<'a>(store: &Store, prompt: &Prompt, sizes: &HashMap<&'a str, i64>, points: bool) -> Result<Vec<&'a str>> {
    let is_code = |path: &str| !is_test(path) && !is_text(path) && (name(path).contains('.') || sizes.get(path).is_some_and(|size| *size <= LAUNCHER));
    let all: i64 = sizes.values().sum();
    let code: i64 = sizes.iter().filter(|(path, _)| is_code(path)).map(|(_, size)| size).sum();
    if all > SMALL_PROJECT && (code > SMALL_CODE || code == 0) {
        return Ok(Vec::new());
    }
    if !points && !prompt.goes_on {
        // Text of the project and not only its names: what is new has no file yet.
        let mut known: HashSet<String> = HashSet::new();
        let mut query = store.conn.prepare_cached("SELECT body FROM chunks WHERE kind = 'file' LIMIT 400")?;
        for body in query.query_map([], |row| row.get::<_, String>(0))? {
            known.extend(stems(&body?));
        }
        let shared = prompt.words.keys().filter(|word| !is_speech(word) && known.contains(*word)).count();
        if shared < 3 {
            return Ok(Vec::new());
        }
    } else if !points {
        return Ok(Vec::new());
    }
    if all <= SMALL_PROJECT {
        return Ok(sizes.keys().copied().collect());
    }
    let mut chosen: Vec<&str> = sizes.keys().copied().filter(|path| is_code(path)).collect();
    // A file of the tests that other tests use.
    let helpers: HashSet<String> = store.links()?.into_iter().filter(|(source, target)| is_test(source) && is_test(target)).map(|(_, target)| target).collect();
    chosen.extend(sizes.iter().filter(|(path, size)| helpers.contains(**path) && **size <= SMALL_FILE).map(|(path, _)| *path));
    Ok(chosen)
}

fn is_speech(word: &str) -> bool {
    SPEECH.contains(&word)
}

/// Words that surely mean a folder: "the worklist of returns", where the folder `returns` defines a worklist. Even an
/// everyday word does then, said once. Either of the two alone says little.
fn sure_places(store: &Store, prompt: &Prompt, paths: &[String]) -> Result<HashSet<String>> {
    let text = prompt.text.to_lowercase();
    let said: HashSet<&str> = text.split(|c: char| !(c.is_alphanumeric() || c == '_')).collect();
    let mut found = HashSet::new();
    let mut query = store.conn.prepare_cached("SELECT body FROM chunks WHERE kind = 'file' AND ref = ?1")?;
    let folders: BTreeSet<&str> = paths.iter().filter(|path| !is_test(path)).map(|path| folder(path)).collect();
    for place in folders {
        let own = name(place).to_lowercase();
        let word = stem(&own);
        if !said.contains(own.as_str()) {
            continue;
        }
        for path in paths.iter().filter(|path| folder(path) == place).take(SMALL_FOLDER) {
            let bodies = query.query_map([path], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            let lines: Vec<String> = bodies.iter().flat_map(|body| body.lines()).map(str::to_owned).collect();
            let defines = code::definitions(path, &lines).into_iter().any(|at| {
                // The name comes right after the word that opens it.
                let named = names_in(&lines[at - 1]).find(|name| !OPENERS.contains(name)).map(stems).unwrap_or_default();
                named.len() == 1 && named[0] != word && !is_speech(&named[0]) && prompt.spoken.contains(&named[0])
            });
            if defines {
                found.insert(word.clone());
                break;
            }
        }
    }
    Ok(found)
}

/// The words of the request that point to one place of the project, the strongest first. `service` in a
/// project with a service.py in every folder points nowhere.
fn topics(prompt: &Prompt, words: &HashMap<&str, HashSet<String>>, changed: &HashMap<String, i64>, places: &HashSet<String>) -> Vec<(String, f64)> {
    let mut found = Vec::new();
    for (word, said) in prompt.words.iter().filter(|(word, _)| !is_speech(word) || places.contains(*word)) {
        let mut folders: HashMap<&str, usize> = HashMap::new();
        let mut recent = 0;
        for (path, _) in words.iter().filter(|(path, words)| words.contains(word) && !is_test(path)) {
            *folders.entry(folder(path)).or_default() += 1;
            recent += usize::from(changed.contains_key(*path));
        }
        let total: usize = folders.values().sum();
        if total == 0 || total > 20 && total * 3 > words.len() {
            continue;
        }
        let together: f64 = folders.values().map(|count| (*count as f64 / total as f64).powi(2)).sum();
        let is_recent = recent * 2 > total;
        let strength = together * (*said.min(&9) as f64).sqrt() * if is_recent { 2.0 } else { 1.0 };
        found.push((word.clone(), if places.contains(word) { strength.max(1.5) } else { strength }));
    }
    found.sort_by(|one, other| other.1.total_cmp(&one.1).then_with(|| one.0.cmp(&other.0)));
    let top = found.first().map_or(0.0, |(_, strength)| *strength);
    // Said once and in passing, a word is no topic.
    found.retain(|(word, strength)| *strength >= 0.5 && *strength >= top * 0.4 && (prompt.words[word] > 1 || *strength == top || places.contains(word)));
    found.truncate(3);
    found
}

/// The files that define a name.
fn places(store: &Store, asked: &str) -> Result<Vec<String>> {
    let mut query = store.conn.prepare_cached(
        "SELECT DISTINCT c.path, c.title FROM chunks_fts JOIN chunks c ON c.id = chunks_fts.rowid
         WHERE chunks_fts MATCH ?1 AND c.kind = 'file' LIMIT 50",
    )?;
    let rows = query.query_map([format!("title : {}", phrase(asked))], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let mut defined = BTreeSet::new();
    for row in rows {
        let (path, title): (String, String) = row?;
        if names_in(&title).any(|word| word == asked) && !is_test(&path) {
            defined.insert(path);
        }
    }
    Ok(defined.into_iter().collect())
}

/// The files that have a name no file defines, such as one inside a text.
fn mentioned(store: &Store, asked: &str) -> Result<Vec<String>> {
    let mut query = store.conn.prepare_cached(
        "SELECT DISTINCT c.path FROM chunks_fts JOIN chunks c ON c.id = chunks_fts.rowid
         WHERE chunks_fts MATCH ?1 AND c.kind = 'file' LIMIT 50",
    )?;
    let found = query.query_map([phrase(asked)], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    Ok(found.into_iter().filter(|path| !is_test(path) && !path.ends_with(".md")).collect())
}

fn phrase(name: &str) -> String {
    format!("\"{}\"", name.split(|c: char| !c.is_alphanumeric()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" "))
}

/// Whether the file holds the thing itself, as the one with `class Bill` does for "bill".
fn defines(store: &Store, path: &str, word: &str) -> Result<bool> {
    let mut query = store.conn.prepare_cached("SELECT title FROM chunks WHERE kind = 'file' AND ref = ?1")?;
    let titles = query.query_map([path], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    Ok(titles.iter().any(|title| names_in(title).skip(1).any(|name| stems(name) == [word])))
}

fn names_in(title: &str) -> impl Iterator<Item = &str> {
    title.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|name| !name.is_empty())
}

fn write(store: &Store, prompt: &Prompt, chosen: &[(String, f64)], is_small: bool, absent: &[String], max_chars: usize, most: usize) -> Vec<String> {
    let mut out: Vec<(String, usize)> = Vec::new();
    let mut left: Vec<(&String, usize)> = Vec::new();
    let mut others = Vec::new();
    let mut is_hidden = false;
    let mut lengths: Vec<usize> = Vec::new();
    for (path, score) in chosen {
        // Every chat starts with these: the agent's own program puts them there.
        let is_there = match name(path) {
            "CLAUDE.md" | "CLAUDE.local.md" => true,
            "AGENTS.md" => *score < NAMED || *score >= FIRST,
            _ => false,
        };
        if is_there || !files::is_open(&store.root, path) {
            continue;
        }
        if *score < NEXT {
            others.push(path);
            continue;
        }
        let Ok(file) = files::load(&store.root, path, files::MAX_SEARCHED) else { continue };
        if file.lines.iter().all(|line| line.trim().is_empty()) {
            continue;
        }
        if *score < NAMED && prompt.asked.leaves_out_text(path, &file.lines) || *score >= FIRST && prompt.asked.leaves_out_text(path, &file.lines) {
            continue;
        }
        // An agent may write a file back from what it was given, so one that cannot be shown as it is only gets named.
        if !is_exact(&file) {
            others.push(path);
            is_hidden = true;
            continue;
        }
        let whole = block(path, &file, &[(1, file.lines.len())]);
        let size = whole.chars().count();
        if *score < ENOUGH {
            left.push((path, size));
            continue;
        }
        let is_named = (NAMED..FIRST).contains(score);
        let most_given = if is_small { usize::MAX } else if is_named { MAX_NAMED } else { MAX_GIVEN };
        let blocks = if size <= max_chars && (is_small || is_named || size <= LONG_FILE) {
            vec![whole]
        } else if is_named && file.lines.len() > 1 && size + LONGEST_LINE < 2 * max_chars && out.len() + 2 <= most {
            // The request names it, so it will be read whole.
            in_two(path, &file)
        } else {
            // One that the request names may take a whole answer.
            vec![in_part(path, &file, prompt, if is_named { max_chars } else { (max_chars / 2).min(LONG_FILE) }, if is_named { 1 } else { 2 })]
        };
        let sizes: Vec<usize> = blocks.iter().map(|block| block.chars().count()).collect();
        let new = sizes.iter().filter(|size| !out.iter().any(|(_, used)| used + *size <= max_chars)).count();
        let given: usize = out.iter().map(|(_, used)| used).sum();
        if blocks[0].is_empty() || given + sizes.iter().sum::<usize>() > most_given || sizes.iter().any(|size| *size > max_chars) || out.len() + new > most {
            left.push((path, size));
            continue;
        }
        if !is_text(path) && !is_test(path) {
            lengths.extend(file.lines.iter().filter(|line| !line.trim().is_empty()).map(|line| line.chars().count()));
        }
        for (block, size) in blocks.into_iter().zip(sizes) {
            match out.iter_mut().find(|(_, used)| used + size <= max_chars) {
                Some((part, used)) => {
                    part.push_str(&block);
                    *used += size;
                }
                None => out.push((block, size)),
            }
        }
    }
    // When nothing can be shown of what was asked for, its name is still worth telling.
    if out.is_empty() && most > 0 && (is_hidden || !left.is_empty()) {
        out.push((String::new(), 0));
    }
    if let Some((part, used)) = out.last_mut() {
        let absent = absent.iter().collect();
        let (line, more) = one_read(&left, max_chars.saturating_sub(*used));
        *used += line.chars().count();
        part.push_str(&line);
        others.splice(0..0, more);
        for (title, paths) in [("Named, but not there yet:", absent), ("There is also, not included:", others)] {
            let line = listed(title, &paths, max_chars.saturating_sub(*used));
            *used += line.chars().count();
            part.push_str(&line);
        }
        // Checks that count the characters of a line cost a chat several calls when it learns of them at the end.
        lengths.sort_unstable();
        if lengths.len() >= MEASURED {
            let line = format!("Of the code lines in these files, 99 in 100 have at most {} characters.\n", lengths[lengths.len() * 99 / 100]);
            if (*used + line.len()) <= max_chars && !part.is_empty() {
                part.push_str(&line);
            }
        }
    }
    out.into_iter().map(|(part, _)| part).filter(|part| !part.is_empty()).collect()
}

/// One command that reads the files left out, so that looking at them is one call, and the files it has no room for.
fn one_read<'a>(left: &[(&'a String, usize)], room: usize) -> (String, Vec<&'a String>) {
    let mut line = "Probably needed too, not included. One call reads them all: tail -n +1".to_owned();
    let mut printed = 0;
    let (mut read, mut more) = (0, Vec::new());
    for &(path, size) in left {
        // A name that a shell would read in another way is only told.
        let is_plain = !path.starts_with('-') && path.chars().all(|c| c.is_alphanumeric() || matches!(c, '/' | '.' | '_' | '-'));
        if is_plain && printed + size <= ONE_READ && line.chars().count() + path.chars().count() + 2 <= room {
            line = line + " " + path;
            printed += size;
            read += 1;
        } else {
            more.push(path);
        }
    }
    (if read == 0 { String::new() } else { line + "\n" }, more)
}

/// A file in two halves of the same size, for two answers.
fn in_two(path: &str, file: &files::Text) -> Vec<String> {
    let all = file.lines.len();
    let half = file.lines.iter().map(|line| line.chars().count() + 1).sum::<usize>() / 2;
    let mut used = 0;
    let first = file.lines.iter().take_while(|line| { used += line.chars().count() + 1; used <= half }).count().clamp(1, all - 1);
    let part = |from: usize, to: usize, which: &str| {
        let text = block(path, file, &[(from, to)]);
        text.replacen(&format!("(only lines {from}-{to} of {all}"), &format!("(whole file in two parts, {which}: lines {from}-{to} of {all}"), 1)
    };
    vec![part(1, first, "first"), part(first + 1, all, "second")]
}

/// Whether nothing in the text is hidden or changed on its way to the agent: credentials, invisible letters, and marks
/// that would end the answer it comes in.
fn is_exact(file: &files::Text) -> bool {
    file.masked.is_empty() && file.lines.iter().all(|line| !MARKS.iter().any(|mark| line.contains(mark)) && digest::visible(line) == *line)
}

/// Paths on one line, with each folder once. As many as there is room for.
fn listed(title: &str, paths: &[&String], room: usize) -> String {
    let mut line = title.to_owned();
    let mut last = None;
    let mut sorted: Vec<&String> = paths.iter().copied().take(MAX_LISTED).collect();
    sorted.sort_by_key(|path| (folder(path), name(path)));
    for path in sorted {
        let next = if last == Some(folder(path)) { format!(", {}", name(path)) } else { format!("{} {path}", if last.is_some() { ";" } else { "" }) };
        if line.chars().count() + next.chars().count() + 1 > room {
            break;
        }
        line += &next;
        last = Some(folder(path));
    }
    if last.is_none() { String::new() } else { line + "\n" }
}

fn block(path: &str, file: &files::Text, ranges: &[(usize, usize)]) -> String {
    let all = file.lines.len();
    let mut out = String::new();
    for &(first, last) in ranges {
        let which = if (first, last) == (1, all) { "whole file".to_owned() } else { format!("only lines {first}-{last} of {all}") };
        out += &format!("== {path} ({which}{})\n{}\n", file.line_ends, file.lines[first - 1..last].join("\n"));
    }
    out
}

/// Files written with their folder that the project does not have.
fn absent(store: &Store, prompt: &Prompt) -> Result<Vec<String>> {
    let mut found = Vec::new();
    for path in &prompt.paths {
        let is_file = path.contains('/') && name(path).rsplit_once('.').is_some_and(|(stem, _)| !stem.is_empty());
        let is_ours = folder(path).split('/').next().is_some_and(|top| store.root.join(top).is_dir());
        if is_file && is_ours && !store.root.join(path).exists() && !path.split('/').any(|part| part == "..") {
            found.push(path.clone());
        }
    }
    Ok(found)
}

/// Of a long file, the parts the request speaks of and where everything else is.
fn in_part(path: &str, file: &files::Text, prompt: &Prompt, max_chars: usize, least: usize) -> String {
    let parts = code::parts(path, &file.lines);
    let step = parts.len().div_ceil(MAX_OUTLINE).max(1);
    let some = if step > 1 { format!("one in {step} of its definitions, ") } else { String::new() };
    let mut outline = format!("== {path} (outline only, {} lines; {some}read what you need)\n", file.lines.len());
    for part in parts.iter().step_by(step) {
        let header: String = file.lines[part.header - 1].trim_end().chars().take(100).collect();
        outline += &format!("{}: {header}\n", part.header);
    }
    let room = max_chars.saturating_sub(outline.chars().count());
    let mut found: Vec<(usize, &code::Part)> = Vec::new();
    for part in &parts {
        let header = &file.lines[part.header - 1];
        let named = names_in(header).filter(|name| prompt.names.contains(*name)).count();
        let said = stems(header).into_iter().collect::<HashSet<_>>().iter().filter(|word| !is_speech(word) && prompt.words.contains_key(*word)).count();
        // One word in common is little: a long file repeats them.
        if named > 0 || said >= least {
            found.push((named * 3 + said, part));
        }
    }
    found.sort_by(|one, other| other.0.cmp(&one.0).then(one.1.header.cmp(&other.1.header)));
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for (_, part) in found.into_iter().take(MAX_LISTED) {
        ranges.push((part.first, part.last.min(part.header + PART_LINES - 1)));
        if block(path, file, &ranges).chars().count() > room {
            ranges.pop();
        }
    }
    ranges.sort_unstable();
    block(path, file, &ranges) + &outline
}
