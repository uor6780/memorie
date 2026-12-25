//! Where the work stands, from facts only: changes, checks, open errors, the last reply, what is unfinished.

use crate::{computer, slips, transcript::is_from_person, warned, words};
use anyhow::Result;
use digest::shorten;
use rusqlite::{OptionalExtension, params};
use std::{
    collections::HashSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Mutex,
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};
use store::{ErrorRow, Note, Store, now as clock};

/// Each part is a list of short lines ready to be read. An empty part is not known, and is left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    /// Files changed and work finished.
    pub done: Vec<String>,
    /// The last checks with their result, and the errors still open.
    pub checks: Vec<String>,
    /// The end of the last reply of the last chat, as the agent wrote it: an agent's word, not the person's.
    pub last_reply: Option<String>,
    /// What is unfinished: todos, uncommitted files, a chat cut off in the middle.
    pub left: Vec<String>,
    /// Commands that this computer refused in earlier chats, and what worked after.
    pub slips: Vec<String>,
}

/// Git answers in a few milliseconds, except in very large projects. Then the text goes without its part.
const GIT_WAIT: Duration = Duration::from_millis(45);
/// The same at the start of a chat, from when it is asked.
const START_WAIT: Duration = Duration::from_millis(150);
/// A chat that did something this recently may still be open beside this one.
const RECENT_MS: i64 = 10 * 60_000;
const CHATS: usize = 6;
const FILES: usize = 12;
/// More files than this at once are a checkout or a build, not somebody's edits.
const MANY_FILES: usize = 60;
const CHECKS: usize = 4;
const ERRORS: usize = 4;
const TODOS: usize = 6;
const COMMITS: usize = 5;
/// Things left by chats before the last one.
const OLDER: usize = 2;
const REPLY_CHARS: usize = 1_300;
/// What a chat said last before it was cut off, and its own list of tasks, as the hooks save them.
const UNFINISHED: &str = "Unfinished";
const TASKS: &str = "Todos";
/// Somebody may have one of their own with this name. The one Memorie installs speaks of memorie.
const AGENT: &str = ".claude/agents/general-purpose.md";

/// What `ahead` asked, and for which project.
static AHEAD: Mutex<Option<(PathBuf, Asked)>> = Mutex::new(None);

/// Answers of Git on their way, and until when they are waited for.
struct Asked {
    status: Receiver<Option<String>>,
    log: Receiver<Option<String>>,
    until: Instant,
}

struct Chat {
    id: String,
    started: i64,
    last_seen: i64,
}

/// Asks Git what is not committed, for the next `now` of this process. Only for the start of a chat: it may take
/// longer there, and other work hides the wait. A chat that is not told spends a call on it.
pub fn ahead(root: &Path) {
    if let Ok(mut ahead) = AHEAD.lock() {
        *ahead = Some((root.to_owned(), ask(root, START_WAIT)));
    }
}

/// Both at once, so that nobody waits for one after the other.
fn ask(root: &Path, wait: Duration) -> Asked {
    Asked {
        status: git(root, &["status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=normal"]),
        log: git(root, &["log", "--no-show-signature", "-n", "30", "--format=%ct %h %s"]),
        until: Instant::now() + wait,
    }
}

/// How things stand at the end of the chats before `current`. It reads the project at `store.root`.
pub fn now(store: &Store, current: Option<&str>) -> Result<State> {
    let chats = chats(store, current)?;
    let Some(last) = chats.first() else { return Ok(State::default()) };
    // It works while the memory is read.
    let asked = AHEAD.lock().ok().and_then(|mut ahead| ahead.take_if(|(root, _)| *root == store.root)).map(|(_, asked)| asked);
    let asked = asked.unwrap_or_else(|| ask(&store.root, GIT_WAIT));
    let mut worked = None;
    for chat in &chats {
        let files = changed(store, chat)?;
        if !files.is_empty() {
            worked = Some((chat, files));
            break;
        }
    }
    let since = worked.as_ref().map_or(last.started, |(chat, _)| chat.started) / 1000;

    let mut state = State::default();
    let files = worked.as_ref().map(|(_, files)| files.as_slice()).unwrap_or_default();
    if let Some((chat, _)) = &worked {
        let which = if chat.id == last.id { "the last chat" } else { "an earlier chat" };
        state.done.push(format!("- Files changed in {which}, {}: {}", ago(chat.last_seen), listed(files, FILES)));
        if chat.id != last.id
            && let Some((id, text)) = last_event(store, &chat.id, "reply")?
        {
            state.done.push(format!("- That chat ended with: {} [event:{id}]", shorten(&one_line(&text), 600)));
        }
    }
    let runs = runs(store, &last.id)?;
    let errors = store.open_errors()?;
    state.last_reply = last_event(store, &last.id, "reply")?.map(|(id, text)| ends(text.trim(), id));

    if let Some(line) = cut_off(store, last)? {
        state.left.push(line);
    }
    let told = worked.as_ref().map(|(chat, _)| chat.id.as_str()).filter(|id| *id != last.id);
    let mut older = 0;
    for (at, chat) in chats.iter().enumerate().skip(1) {
        let is_recent = clock() - chat.last_seen < RECENT_MS;
        // The same words in two windows are told once.
        let request = |line: &str| line.split_once("]: ").map(|(_, request)| request.to_owned());
        let cut = cut_off(store, chat)?.filter(|line| state.left.iter().all(|known| request(known) != request(line)));
        let is_cut = cut.is_some();
        if let Some(line) = cut {
            if is_recent {
                state.left.push(line);
            } else if older < OLDER && !is_told(store, &chats[..at], line.split('"').nth(1).unwrap_or_default())? {
                state.left.push(line);
                older += 1;
            }
        }
        // A small task in between does not finish what the chat before it left.
        if !is_cut
            && older < OLDER
            && told != Some(chat.id.as_str())
            && let Some((id, reply)) = last_event(store, &chat.id, "reply")?
            && let Some(open) = open_text(&reply)
            && !is_told(store, &chats[..at], &open)?
        {
            let open = shorten(&one_line(&open), 400);
            state.left.push(format!("- An earlier chat, {}, ended with this open, and no later one tells of it [event:{id}]: {open}", ago(chat.last_seen)));
            older += 1;
        }
    }
    if let Some(tasks) = tasks(store, &last.id)? {
        state.left.push(tasks);
    }
    state.slips = slips::lines(store)?;
    let facts = computer::facts(&state.slips);
    state.slips.extend(facts);
    let notes = store.notes(Some("current"))?;
    let todos = todos(&notes);
    // Files written from the shell are only known by their own time.
    let last_edit: i64 = store.conn.query_row(
        "SELECT max((SELECT coalesce(max(ts), 0) FROM edits), (SELECT coalesce(max(mtime), 0) FROM files))",
        [],
        |row| row.get(0),
    )?;
    for note in todos.iter().take(TODOS) {
        // Nobody takes a task off when it is done, so an old one is told as what it is.
        let old = if note.ts < last_edit { format!(", noted {}; files changed since, so it may be done", ago(note.ts)) } else { String::new() };
        state.left.push(format!("- To do{old}: {} [note:{}]", shorten(&one_line(&note.text), 300), note.id));
    }
    if todos.len() > TODOS {
        state.left.push(format!("- {} more to do, in `memorie notes`", todos.len() - TODOS));
    }
    let warned = worked.as_ref().and_then(|(chat, files)| warned::line(store, &chat.id, files).unwrap_or_default());
    // All that needs no Git is read by now.
    let status = answer(asked.status, asked.until);
    let is_late = status.is_none();
    let uncommitted = status.flatten().map(|text| read_status(&text));
    let log = answer(asked.log, asked.until).flatten().unwrap_or_default();
    let commits: Vec<String> = log
        .lines()
        .filter_map(|line| line.split_once(' '))
        .filter(|(time, _)| time.parse::<i64>().is_ok_and(|time| time >= since))
        .map(|(_, commit)| shorten(&digest::redact(&one_line(commit)), 100))
        .collect();
    if !commits.is_empty() {
        state.done.push(format!("- Commits since that chat began, newest first: {}", listed(&commits, COMMITS)));
    }
    state.checks = checks(store, runs, &errors, files, uncommitted.as_deref().unwrap_or_default());
    state.checks.extend(warned);
    match uncommitted.as_deref() {
        // Without this the next chat asks Git for it.
        Some([]) => state.left.push("- Git status: nothing uncommitted".to_owned()),
        Some(files) => state.left.push(format!("- Git status, not committed: {}", listed(files, FILES))),
        None => {}
    }
    if is_late {
        state.left.push("- Git status: not read in time; it only matters for a task about commits".to_owned());
    }
    Ok(state)
}

/// The latest chats where a person asked something, the newest first.
fn chats(store: &Store, current: Option<&str>) -> Result<Vec<Chat>> {
    // One question for each chat: SQLite turns an EXISTS inside the first query into a walk over every event.
    let mut query = store.conn.prepare_cached("SELECT id, started, last_seen FROM sessions WHERE id IS NOT ?1 ORDER BY last_seen DESC, id")?;
    let mut asked = store.conn.prepare_cached("SELECT 1 FROM events WHERE session = ?1 AND kind = 'prompt' LIMIT 1")?;
    let mut chats = Vec::new();
    let mut rows = query.query([current])?;
    while let Some(row) = rows.next()? {
        let chat = Chat { id: row.get(0)?, started: row.get(1)?, last_seen: row.get(2)? };
        if asked.exists([&chat.id])? {
            chats.push(chat);
        }
        if chats.len() == CHATS {
            break;
        }
    }
    Ok(chats)
}

/// What the chat edited, and what was written while it was at work, because many files are changed from the shell.
fn changed(store: &Store, chat: &Chat) -> Result<Vec<String>> {
    let mut query = store
        .conn
        .prepare_cached("SELECT path FROM edits WHERE session = ?1 GROUP BY path ORDER BY max(id) DESC")?;
    let mut files: Vec<String> = query.query_map([&chat.id], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
    let worked = store
        .conn
        .prepare_cached("SELECT min(ts), max(ts) FROM events WHERE session = ?1")?
        .query_row([&chat.id], |row| Ok((row.get::<_, Option<i64>>(0)?, row.get::<_, Option<i64>>(1)?)))?;
    if let (Some(from), Some(to)) = worked {
        let mut query = store.conn.prepare_cached(
            "SELECT path FROM files WHERE mtime BETWEEN ?1 AND ?2 ORDER BY mtime DESC LIMIT ?3",
        )?;
        let written = query
            .query_map(params![from, to, MANY_FILES as i64 + 1], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        if written.len() <= MANY_FILES {
            files.extend(written);
        }
    }
    let mut seen = HashSet::new();
    files.retain(|path| seen.insert(path.clone()));
    for path in &mut files {
        let is_gone = !store.root.join(&path).exists();
        *path = one_line(path);
        if is_gone {
            path.push_str(" (gone now)");
        }
    }
    Ok(files)
}

/// The last result of each check that still says something, and whether files changed after it.
struct Run {
    name: String,
    ok: Option<bool>,
    ts: i64,
    is_check: bool,
    times: usize,
}

fn runs(store: &Store, session: &str) -> Result<Vec<Run>> {
    let mut query = store.conn.prepare_cached(
        "SELECT command, ok, ts FROM runs WHERE ts >= (SELECT started FROM sessions WHERE id = ?1) - 86400000 ORDER BY id DESC LIMIT 100",
    )?;
    // The newest result of each one counts, with how many times it ran.
    let mut runs: Vec<Run> = Vec::new();
    for run in query.query_map([session], |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<bool>>(1)?, row.get(2)?)))? {
        let (command, ok, ts) = run?;
        let (mut names, is_check) = digest::run_names(&command);
        // A line that passed passed whole. Which part of it failed is not known.
        if ok == Some(false) && names.len() > 1 {
            names = vec![names.join(" && ")];
        }
        for name in names {
            // `run_tests.py export` and `run_tests.py claims` are the same script of the project.
            let script = |name: &str| if is_check { name.to_owned() } else { name.split(' ').take(2).collect::<Vec<_>>().join(" ") };
            match runs.iter_mut().find(|run| script(&run.name) == script(&name)) {
                Some(run) => run.times += 1,
                None => runs.push(Run { name, ok, ts, is_check, times: 1 }),
            }
        }
    }
    // Many projects check themselves with a script of their own. One that ran once was only a trial.
    runs.retain(|run| run.is_check || run.times > 1);
    // A longer line that failed says nothing any more when all its parts passed later.
    let passed: Vec<(String, i64)> = runs.iter().filter(|run| run.ok == Some(true)).map(|run| (run.name.clone(), run.ts)).collect();
    runs.retain(|run| {
        run.ok == Some(true) || !run.name.split(" && ").all(|part| passed.iter().any(|(known, later)| known == part && *later >= run.ts))
    });
    runs.truncate(CHECKS);
    Ok(runs)
}

fn checks(store: &Store, runs: Vec<Run>, errors: &[ErrorRow], changed: &[String], uncommitted: &[String]) -> Vec<String> {
    let uncommitted = uncommitted.iter().filter_map(|file| file.split_once(' ')).map(|(_, path)| path);
    let written = changed.iter().map(String::as_str).chain(uncommitted).filter_map(|path| {
        let time = fs::metadata(store.root.join(path)).ok().filter(|found| found.is_file())?.modified().ok()?;
        Some((time.duration_since(UNIX_EPOCH).ok()?.as_millis() as i64, path))
    });
    let newest = written.max();
    let mut lines: Vec<String> = runs
        .into_iter()
        .map(|Run { name, ok, ts, .. }| {
            let result = match ok {
                Some(true) => "Passed",
                Some(false) => "FAILED",
                None => "Ran, result not known",
            };
            let old = newest
                .filter(|(time, _)| *time > ts + 1_000)
                .map(|(_, path)| format!("; not run since {path} changed"))
                .unwrap_or_default();
            format!("- {result}, {}: `{}`{old}", ago(ts), shorten(&one_line(&name), 160))
        })
        .collect();
    for error in errors.iter().take(ERRORS) {
        let place = match (&error.path, error.line) {
            (Some(path), Some(line)) => format!("{path}:{line}: "),
            (Some(path), None) => format!("{path}: "),
            _ => String::new(),
        };
        let line = format!("- Error not seen fixed yet: {place}{} [error:{}]", shorten(&one_line(&error.message), 180), error.id);
        lines.push(line);
    }
    if errors.len() > ERRORS {
        lines.push(format!("- {} more, in `memorie errors`", errors.len() - ERRORS));
    }
    lines
}

/// The request of a chat that nobody answered.
fn cut_off(store: &Store, chat: &Chat) -> Result<Option<String>> {
    let Some((asked, text)) = last_event(store, &chat.id, "prompt")? else { return Ok(None) };
    let is_answered: bool = store
        .conn
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM events WHERE session = ?1 AND id > ?2 AND kind = 'reply' AND tool IS NOT ?3)")?
        .query_row(params![chat.id, asked, UNFINISHED], |row| row.get(0))?;
    if is_answered || !is_from_person(&text) {
        return Ok(None);
    }
    let last_step: Option<String> = store
        .conn
        .prepare_cached("SELECT title FROM events WHERE session = ?1 AND id > ?2 AND kind = 'tool' AND tool NOT IN ('Handoff', 'SessionNote', ?3)
             ORDER BY id DESC LIMIT 1")?
        .query_row(params![chat.id, asked, TASKS], |row| row.get(0))
        .optional()?;
    let state = if clock() - chat.last_seen < RECENT_MS {
        "has no reply yet: that chat was cut off, or is still open and working"
    } else {
        "never got a reply: the chat was cut off"
    };
    // A mail or a log that the person pasted is not what they ask for.
    let own = one_line(&words::own_words(&text, asked));
    let request = if own.is_empty() { "(only pasted text)".to_owned() } else { format!("\"{}\"", shorten(&own, 100)) };
    let step = match last_step {
        Some(step) => format!(". Its last saved step: {}", shorten(&one_line(&step), 160)),
        None => ". No step of it was saved".to_owned(),
    };
    Ok(Some(format!("- This request, {}, {state} [event:{asked}]: {request}{step}", ago(chat.last_seen))))
}

/// The tasks in the notes, the newest first. One that says again what a newer one says was replaced by it.
fn todos(notes: &[Note]) -> Vec<&Note> {
    let words = |note: &Note| -> HashSet<String> {
        note.text.split(|c: char| !c.is_alphanumeric()).filter(|word| word.chars().count() > 3).map(str::to_lowercase).collect()
    };
    let mut todos: Vec<&Note> = notes.iter().filter(|note| note.kind == "todo").collect();
    todos.sort_by_key(|note| std::cmp::Reverse(note.id));
    let mut kept: Vec<(HashSet<String>, &Note)> = Vec::new();
    for note in todos {
        let said = words(note);
        if kept.iter().all(|(newer, _)| said.intersection(newer).count() * 2 < said.len().min(newer.len()).max(1)) {
            kept.push((said, note));
        }
    }
    kept.into_iter().map(|(_, note)| note).collect()
}

/// The tasks that the agent of a chat had on its own list and did not finish.
fn tasks(store: &Store, session: &str) -> Result<Option<String>> {
    let list: Option<String> = store
        .conn
        .prepare_cached("SELECT body FROM events WHERE session = ?1 AND kind = 'tool' AND tool = ?2 ORDER BY ts DESC, id DESC LIMIT 1")?
        .query_row([session, TASKS], |row| row.get(0))
        .optional()?;
    let list = list.unwrap_or_default();
    let open: Vec<String> = list
        .lines()
        .filter_map(|line| match line.trim().split_at_checked(3)? {
            ("[ ]", task) => Some(shorten(&one_line(task), 160)),
            ("[>]", task) => Some(format!("{} (begun)", shorten(&one_line(task), 160))),
            _ => None,
        })
        .collect();
    let more = open.len().saturating_sub(TODOS);
    let mut list = open[..open.len() - more].join("; ");
    if more > 0 {
        list += &format!("; and {more} more");
    }
    Ok((!open.is_empty()).then(|| format!("- Open on the last chat's own task list: {list}")))
}

fn last_event(store: &Store, session: &str, kind: &str) -> Result<Option<(i64, String)>> {
    Ok(store
        .conn
        .prepare_cached("SELECT id, body FROM events WHERE session = ?1 AND kind = ?2 ORDER BY id DESC LIMIT 1")?
        .query_row([session, kind], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?)
}

/// The start, with the result, and the part that says what is left: under its own heading, or else the end.
fn ends(text: &str, id: i64) -> String {
    let text = digest::visible(text);
    let length = text.chars().count();
    if length <= REPLY_CHARS {
        return text.to_string();
    }
    let start: String = text.chars().take(REPLY_CHARS / 3).collect();
    // Whole words, and whole lines where there are any near.
    let start = start.rsplit_once('\n').filter(|(kept, _)| kept.len() * 2 > start.len()).or(start.rsplit_once(' ')).map_or(&*start, |(kept, _)| kept);
    let most = REPLY_CHARS * 2 / 3;
    let end: String = match open_part(&text).filter(|at| *at >= start.len()) {
        Some(at) if text[at..].chars().count() > most => shorten(&text[at..], most),
        _ => {
            let end: String = text.chars().skip(length - most).collect();
            let near = end.split_once('\n').filter(|(_, kept)| kept.len() * 2 > end.len()).or(end.split_once(' '));
            near.map_or_else(|| end.clone(), |(_, kept)| kept.to_owned())
        }
    };
    format!("{start}\n[... cut; all of it: memory_open event:{id} ...]\n{end}")
}

/// What a chat asked, answered last and changed, in small letters.
fn spoken(store: &Store, chat: &Chat) -> Result<String> {
    let mut all: Vec<String> = changed(store, chat)?;
    for kind in ["prompt", "reply"] {
        all.extend(last_event(store, &chat.id, kind)?.map(|(_, text)| text));
    }
    Ok(format!("{}\n", all.join("\n")).to_lowercase())
}

/// Whether the `later` chats speak of half of what `text` names: then they did it, or tell themselves what is left.
fn is_told(store: &Store, later: &[Chat], text: &str) -> Result<bool> {
    const COMMON: [&str; 24] = [
        "still", "open", "left", "then", "with", "this", "that", "from", "have", "need", "needs", "next", "step", "steps", "done", "remaining", "pending",
        "unfinished", "points", "after", "queda", "falta", "pendiente", "para",
    ];
    let later = later.iter().map(|chat| spoken(store, chat)).collect::<Result<String>>()?;
    let later: HashSet<&str> = later.split(|c: char| !c.is_alphanumeric()).collect();
    let text = text.to_lowercase();
    let names: HashSet<&str> =
        text.split(|c: char| !c.is_alphanumeric()).filter(|word| word.chars().count() > 3 && !COMMON.contains(word)).collect();
    Ok(names.is_empty() || names.iter().filter(|name| later.contains(*name)).count() * 2 >= names.len())
}

/// What a reply says is not finished: the part under such a heading, or else the sentences that say it.
fn open_text(reply: &str) -> Option<String> {
    const OPEN: [&str; 15] = [
        "still to do", "left to do", "still open", "still missing", "still need", "remains to", "remaining:", "not done yet", "not started", "next step",
        "unfinished", "queda por", "quedan por", "falta por", "pendiente",
    ];
    const NOTHING: [&str; 5] = ["nothing", "none", "nada", "no open", "ningun"];
    let text = digest::visible(reply);
    let open = match open_part(&text) {
        Some(at) => text[at..].to_owned(),
        None => {
            let says = |sentence: &&str| OPEN.iter().any(|words| sentence.to_lowercase().contains(words));
            text.lines().flat_map(|line| line.split_inclusive(". ")).filter(says).collect::<Vec<_>>().join(" ")
        }
    };
    let start: String = open.chars().take(80).collect::<String>().to_lowercase();
    (!open.trim().is_empty() && !NOTHING.iter().any(|word| start.contains(word))).then_some(open)
}

/// Where a heading, or a short line that ends in a colon, begins what is unfinished.
fn open_part(text: &str) -> Option<usize> {
    const OPEN: [&str; 16] = [
        "still open", "open point", "open question", "left to do", "what is left", "what's left", "remaining", "not done", "pending", "next step",
        "to do", "unfinished", "pendiente", "queda", "falta", "siguiente",
    ];
    let mut from = 0;
    let mut found = None;
    for line in text.split_inclusive('\n') {
        let start = from;
        from += line.len();
        let line = line.trim();
        let is_heading = line.starts_with(['#', '*']) || line.trim_end_matches('*').ends_with(':');
        let line = line.to_lowercase();
        if is_heading && line.chars().count() <= 80 && OPEN.iter().any(|words| line.contains(words)) {
            found = Some(start);
        }
    }
    found
}

fn one_line(text: &str) -> String {
    digest::visible(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn listed(items: &[String], most: usize) -> String {
    let more = items.len().saturating_sub(most);
    let list = items[..items.len() - more].join(", ");
    if more == 0 { list } else { format!("{list} and {more} more") }
}

fn ago(ts: i64) -> String {
    let minutes = (clock() - ts).max(0) / 60_000;
    let (count, unit) = match minutes {
        0 => return "just now".into(),
        1..60 => (minutes, "minute"),
        60..2_880 => (minutes / 60, "hour"),
        _ => (minutes / 1_440, "day"),
    };
    format!("{count} {unit}{} ago", if count == 1 { "" } else { "s" })
}

// Git

/// Each changed file with its state, such as `M src/a.rs`; `new` is one Git does not follow.
fn read_status(text: &str) -> Vec<String> {
    let mut files = Vec::new();
    let mut parts = text.split('\0');
    while let Some(part) = parts.next() {
        let Some((state, path)) = part.split_at_checked(3) else { continue };
        let state = state.trim();
        // The old name of a moved file comes after it.
        if state.contains(['R', 'C']) {
            parts.next();
        }
        files.push(format!("{} {}", if state == "??" { "new" } else { state }, one_line(path)));
    }
    files
}

/// Reads only: it takes no lock, and a program that the repository names for watching files is not started.
fn git(root: &Path, args: &[&str]) -> Receiver<Option<String>> {
    let (send, receive) = mpsc::channel();
    // Most answers take 20 ms. Where there is no repository it is known at once.
    if !root.ancestors().any(|folder| folder.join(".git").exists()) {
        _ = send.send(None);
        return receive;
    }
    let mut command = Command::new("git");
    command
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false", "-C"])
        .arg(root)
        .args(args)
        // The project may be a folder of a larger repository.
        .args(["--", "."])
        // What Memorie installed itself is nobody's work.
        .args([":(exclude).*/skills/memorie*", ":(exclude).*/agents/memorie*"])
        .args(fs::read_to_string(root.join(AGENT)).is_ok_and(|text| text.contains("memorie")).then(|| format!(":(exclude){AGENT}")))
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
        command.env_remove(name);
    }
    thread::spawn(move || {
        let text = command.spawn().ok().and_then(|mut child| {
            let mut text = Vec::new();
            child.stdout.take()?.read_to_end(&mut text).ok()?;
            child.wait().ok()?.success().then(|| String::from_utf8_lossy(&text).into_owned())
        });
        send.send(text)
    });
    receive
}

/// `None` when it is not ready in time, and `Some(None)` when Git has nothing to say about this folder.
fn answer(git: Receiver<Option<String>>, deadline: Instant) -> Option<Option<String>> {
    git.recv_timeout(deadline.saturating_duration_since(Instant::now())).ok()
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
