//! How a project begins by itself: what a chat hears in a folder that is not a project yet, the moment its first file
//! is made, and what was said until then. Until that moment nothing is written, so a question leaves nothing behind.

use crate::{
    Agent, handoff,
    hook::first_line,
    tools,
    transcript::{self, is_from_person},
};
use anyhow::Result;
use digest::shorten;
use rusqlite::params;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime},
};
use store::{NewEvent, Store, registry};

/// What every chat knows of Memorie, once. Each call of the chat pays for it again, so what the MCP server says of saving is not here.
const ABOUT: &str = "Memorie is at work here: one memory that all agents on this computer share. What earlier chats said and did comes by \
itself, and this chat is kept by itself, with the user's words and what each file is for.";
const DELEGATE: &str = " Delegated work costs least in subagents that stay short: one task with a clear end each, a new subagent for a new \
subject, a brief result. `memorie-light` does files, code, shell and web work for fewer tokens; the built-in ones have every tool.";
const FORM: &str = "\
```
<!-- memorie:page v1 -->
# <name of the project>

## About

<two or three sentences: what it is, what kind of person it is for, how it is used. No names of people>
```
Memorie adds the rest of the page by itself. If the user does not want it, run `memorie page --no`.";
/// Newer files than this belong to the command that just ended.
const RECENT: Duration = Duration::from_secs(600);
/// To see which files a command changed.
const LOOK_LIMIT: Duration = Duration::from_millis(30);
const LOOK_FILES: usize = 4_000;
const RECORD_BYTES: u64 = 4 << 20;
/// Marks a chat whose words from before the project are in the memory.
const KEPT: &str = "begin:said";
const TITLE_CHARS: usize = 120;
const A_DAY: Duration = Duration::from_secs(24 * 60 * 60);
const BUILT: [&str; 7] = ["node_modules", "target", "__pycache__", "dist", "build", "venv", "vendor"];

/// The passage on Memorie for a new chat of `agent`.
pub(crate) fn about(agent: Agent) -> String {
    format!("{ABOUT}{}", if agent == Agent::Claude { DELEGATE } else { "" })
}

/// How to start a new project, for the first request in it.
pub(crate) fn first_step(root: &Path) -> Option<String> {
    let place = if registry::is_general(root) {
        "The open folder is a general one. If this request starts a new project, make a folder of its own for it, and start by \
         creating MEMORIE.md there."
    } else {
        "This is a new project and its folder is empty. If this request builds something, start by creating MEMORIE.md at its root."
    };
    share::page::is_on().then(|| {
        format!(
            "Memorie: {place} Its exact form:\n{FORM}\nStart your answer by telling the user, in one line written before any tool call \
             and in the language of this request: as this is a new project, you begin with MEMORIE.md, the page that says what it is. Right \
             after that line, in the same turn, send the calls that write the page and the project's first files, the page first. A question \
             that builds nothing needs none of this."
        )
    })
}

/// For `memorie page` where the shell may not write to the memory: the agent's own tool still writes in the project.
pub fn by_hand() -> String {
    let form = FORM.rsplit_once("\n```").map_or(FORM, |(form, _)| form);
    format!(
        "The shell of this chat may not write to Memorie's folder, so `memorie page` cannot run here. Nothing is lost: write MEMORIE.md at \
         the root of the project with your own Write tool, in this form. Memorie then adds the rest and keeps it current. No need to run \
         this again or to leave the sandbox.\n{form}\n```"
    )
}

/// Said when Memorie had to write the page.
pub(crate) const MADE: &str = "Memorie: this is a new project and had no MEMORIE.md, so Memorie has just written it. Tell the user so in one \
line, in their language. Then read it and put two or three sentences under \"About\": what the project is, what kind of person it is for, how it is used. No names of people.";

/// The project of a hook call from a folder that is in none, when there is one.
pub(crate) struct Begun {
    pub root: PathBuf,
    /// This call is what brings the chat into the project.
    pub is_entry: bool,
    /// It had another project before.
    pub is_move: bool,
    /// The project has just been made.
    pub is_new: bool,
}

/// Where the chat goes on, once it changed a file of a project below the open folder.
fn link(session: &str) -> Option<PathBuf> {
    let name = store::project_id(Path::new(session));
    (!session.is_empty()).then_some(())?;
    Some(store::data_dir().ok()?.join(registry::CHATS).join(name))
}

fn linked(session: &str) -> Option<PathBuf> {
    let root = PathBuf::from(fs::read_to_string(link(session)?).ok()?);
    (root.is_dir() && registry::project_above(&root).as_ref() == Some(&root)).then_some(root)
}

fn keep_link(session: &str, root: &Path) -> Option<()> {
    let file = link(session)?;
    store::private_dir(file.parent()?).ok()?;
    let _ = registry::tidy_chats();
    fs::write(file, root.to_str()?).ok()
}

/// Finds the project of a call from `folder`, which is in none. `None` when there is still none.
pub(crate) fn project(agent: Agent, input: &Value, folder: &Path) -> Option<Begun> {
    let session = input["session_id"].as_str().unwrap_or_default();
    let before = linked(session);
    let changed = if input["hook_event_name"] == "PostToolUse" { changed(agent, input, folder, None) } else { None };
    let Some((root, file)) = changed else {
        return before.map(|root| Begun { root, is_entry: false, is_move: false, is_new: false });
    };
    if before.as_ref() == Some(&root) {
        return Some(Begun { root, is_entry: false, is_move: false, is_new: false });
    }
    let is_new = is_begun(input, &root, &file);
    if registry::project_above(&root).is_none() && !registry::add(&root).ok()? || registry::is_ignored(&root).ok()? {
        return None;
    }
    // The file stays, empty, when the project it had was forgotten.
    let is_move = link(session).is_some_and(|file| file.exists());
    if !fs::canonicalize(folder).is_ok_and(|folder| folder.starts_with(&root)) {
        keep_link(session, &root);
    }
    Some(Begun { root, is_entry: true, is_move, is_new })
}

/// Whether the project got its first files in this chat. An agent may run `git init`, and even commit, before Memorie sees a file.
fn is_begun(input: &Value, root: &Path, file: &Path) -> bool {
    let is_listed = registry::list().is_ok_and(|known| known.iter().any(|project| project.root == root));
    !is_listed && file.exists() && is_new_since(root, started(input))
}

/// The project outside the open one that a tool of the chat changed a file of. The chat stays where it is.
pub(crate) struct Beside {
    pub root: PathBuf,
    pub file: PathBuf,
    pub is_entry: bool,
    pub is_new: bool,
}

pub(crate) fn beside(agent: Agent, input: &Value, open: &Path) -> Option<Beside> {
    let (root, file) = changed(agent, input, open, Some(open))?;
    let is_entry = !registry::list().ok()?.iter().any(|project| project.root == root);
    // A worktree has the files of another folder.
    if is_entry && root.join(".git").is_file() || !registry::may_begin(&root) {
        return None;
    }
    let is_new = is_begun(input, &root, &file);
    (registry::add(&root).ok()?).then_some(Beside { root, file, is_entry, is_new })
}

/// The project that a tool changed a file of, and the file. With `open`, only one outside that project.
fn changed(agent: Agent, input: &Value, folder: &Path, open: Option<&Path>) -> Option<(PathBuf, PathBuf)> {
    let place = |file: &Path, folder: &Path| {
        // Most calls stay in the open project, and they end here.
        let is_in = |path: &Path| open.is_some_and(|open| path.starts_with(open));
        if is_in(file) && !file.components().any(|part| part.as_os_str() == "..") {
            return None;
        }
        registry::place_of(file, folder).filter(|root| !is_in(root))
    };
    let tool = input["tool_name"].as_str()?;
    let folder = input["cwd"].as_str().map_or(folder, Path::new);
    if tool != "Bash" {
        let response = input["tool_response"].as_str().unwrap_or_default();
        if response.contains("failed") && !response.contains("Success") {
            return None;
        }
        return tools::changes(tool, &input["tool_input"]).iter().find_map(|change| {
            let file = folder.join(&change.path);
            Some((place(&file, folder)?, file))
        });
    }
    let command = input["tool_input"]["command"].as_str()?;
    tools::output(agent, command, &input["tool_response"])?;
    if handoff::only_looks(command) && !command.contains("mkdir") {
        return None;
    }
    let since = started(input).max(SystemTime::now() - RECENT);
    let end = Instant::now() + LOOK_LIMIT;
    let mut left = LOOK_FILES;
    let mut seen: Vec<PathBuf> = Vec::new();
    // What the command names comes first: a general folder is never read whole.
    for named in named(command, folder).into_iter().chain([folder.join("any")]) {
        let Some(root) = place(&named, folder).filter(|root| !seen.contains(root)) else { continue };
        // A chat in a project of its own hears of the files there by that project.
        if let Some(file) = newer(&root, since, end, &mut left) {
            return Some((root, file));
        }
        seen.push(root);
    }
    None
}

/// The files and folders a command line names, as far as they exist.
fn named(command: &str, folder: &Path) -> Vec<PathBuf> {
    let home = env::var_os("HOME").map(PathBuf::from);
    let mut words = vec![String::new()];
    let mut quote = None;
    for letter in command.chars().take(20_000) {
        match (quote, letter) {
            (Some(open), _) if open == letter => quote = None,
            (None, '"' | '\'') => quote = Some(letter),
            (None, _) if letter.is_whitespace() || ";&|<>()=".contains(letter) => words.push(String::new()),
            _ => words.last_mut().expect("never empty").push(letter),
        }
    }
    let mut bases = vec![folder.to_path_buf()];
    let mut found = Vec::new();
    let mut is_step = false;
    for word in words.iter().filter(|word| !word.is_empty()).take(400) {
        let path = match (word.strip_prefix("~/").or_else(|| word.strip_prefix("$HOME/")), &home) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => PathBuf::from(word),
        };
        let steps = if path.is_absolute() { vec![path] } else { bases.iter().map(|base| base.join(&path)).collect() };
        for path in steps.into_iter().filter(|path| path.symlink_metadata().is_ok()) {
            if path.is_dir() {
                if is_step && !bases.contains(&path) && bases.len() < 8 {
                    bases.push(path.clone());
                }
                // A folder counts by what is in it.
                found.push(path.join("any"));
            } else {
                found.push(path);
            }
        }
        is_step = matches!(word.as_str(), "cd" | "pushd" | "-C");
    }
    found
}

/// A file below `dir` that changed after `since`, leaving out what tools make for themselves.
fn newer(dir: &Path, since: SystemTime, end: Instant, left: &mut usize) -> Option<PathBuf> {
    let mut waiting = std::collections::VecDeque::from([dir.to_path_buf()]);
    while let Some(dir) = waiting.pop_front() {
        for item in fs::read_dir(dir).into_iter().flatten().flatten() {
            if *left == 0 || Instant::now() > end {
                return None;
            }
            *left -= 1;
            let (name, Ok(kind)) = (item.file_name(), item.file_type()) else { continue };
            let name = name.to_string_lossy();
            if name.starts_with('.') || BUILT.contains(&&*name) {
                continue;
            }
            if kind.is_dir() {
                waiting.push_back(item.path());
            } else if kind.is_file() && item.metadata().and_then(|found| found.modified()).is_ok_and(|at| at >= since) {
                return Some(item.path());
            }
        }
    }
    None
}

/// When the chat began, as far as its record says.
fn started(input: &Value) -> SystemTime {
    let made = record(input).and_then(|path| fs::metadata(path).ok()).and_then(|found| found.created().or_else(|_| found.modified()).ok());
    // Some systems keep times by the second.
    made.unwrap_or_else(|| SystemTime::now() - RECENT) - Duration::from_secs(1)
}

fn record(input: &Value) -> Option<&Path> {
    input["transcript_path"].as_str().filter(|path| !path.is_empty()).map(Path::new)
}

/// No commits and no files of its own: what an editor or an agent puts there for itself does not count.
pub(crate) fn is_new(root: &Path) -> bool {
    !has_commits(root) && no_files(root, &|_| false)
}

/// The same for one that got its first files since the chat began.
fn is_new_since(root: &Path, since: SystemTime) -> bool {
    let is_later = |file: &Path| fs::metadata(file).and_then(|found| found.created()).is_ok_and(|made| made >= since);
    // A new project may have been pushed already; what came from a remote brings these.
    let git = root.join(".git");
    let is_clone = ["packed-refs", "FETCH_HEAD", "refs/remotes/origin/HEAD"].iter().any(|name| git.join(name).exists())
        && fs::read_to_string(git.join("config")).is_ok_and(|text| text.contains("[remote "));
    !is_clone && (!share::page::exists(root) || is_later(&root.join(registry::PAGE))) && no_files(root, &is_later)
}

fn has_commits(root: &Path) -> bool {
    let git = root.join(".git");
    // A worktree or a submodule is part of a project that exists.
    let has_refs = |dir: &Path| {
        let mut waiting = vec![dir.to_path_buf()];
        while let Some(dir) = waiting.pop() {
            for item in fs::read_dir(dir).into_iter().flatten().flatten() {
                if item.path().is_dir() { waiting.push(item.path()) } else { return true }
            }
        }
        false
    };
    git.is_file() || git.join("packed-refs").exists() || has_refs(&git.join("refs/heads")) || has_refs(&git.join("refs/remotes"))
}

fn no_files(root: &Path, may_be: &dyn Fn(&Path) -> bool) -> bool {
    const NOT_ITS_OWN: [&str; 6] = ["CLAUDE.md", "AGENTS.md", "GEMINI.md", "Thumbs.db", "desktop.ini", registry::PAGE];
    let mut left = 500;
    let mut waiting = vec![root.to_path_buf()];
    while let Some(dir) = waiting.pop() {
        // A folder that cannot be read may hold anything.
        let Ok(items) = fs::read_dir(&dir) else { return false };
        for item in items.flatten() {
            let name = item.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || dir == root && NOT_ITS_OWN.contains(&&*name) {
                continue;
            }
            left -= 1;
            if left == 0 {
                return false;
            }
            if item.file_type().is_ok_and(|kind| kind.is_dir()) {
                if !BUILT.contains(&&*name) {
                    waiting.push(item.path());
                }
            } else if !may_be(&item.path()) {
                return false;
            }
        }
    }
    true
}

/// What a chat hears in a folder that is no project yet.
pub(crate) fn outside(agent: Agent, input: &Value, folder: &Path) -> Option<String> {
    let is_main = input["agent_id"].as_str().unwrap_or_default().is_empty();
    let folder = fs::canonicalize(folder).ok().filter(|_| is_main)?;
    let is_wide = registry::is_general(&folder) && is_the_persons(&folder);
    if store::is_temporary(&folder) || registry::is_forgotten(&folder) || !is_wide && !registry::may_begin(&folder) {
        return None;
    }
    let text = match input["hook_event_name"].as_str()? {
        "SessionStart" if !matches!(input["source"].as_str(), Some("compact" | "resume")) => about(agent),
        "UserPromptSubmit" => {
            let prompt = input["prompt"].as_str().unwrap_or_default();
            let is_empty = is_wide || is_new(&folder) && !share::page::exists(&folder);
            (is_empty && is_from_person(prompt) && is_first(agent, input, prompt)).then(|| first_step(&folder)).flatten()?
        }
        _ => return None,
    };
    Some(json!({"hookSpecificOutput": {"hookEventName": input["hook_event_name"], "additionalContext": text}}).to_string())
}

/// The home folder and those in it, or on a disk of the person. Not `/usr`.
fn is_the_persons(folder: &Path) -> bool {
    let home = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")).filter(|home| !home.is_empty());
    let is_home = home.and_then(|home| fs::canonicalize(home).ok()).is_some_and(|home| folder.starts_with(home));
    is_home || !store::is_off_limits(folder)
}

/// Whether nothing was asked before in this chat. Its record may have this request already.
fn is_first(agent: Agent, input: &Value, prompt: &str) -> bool {
    let said = record(input).map(|record| said(agent, record)).unwrap_or_default();
    said.iter().filter(|line| line.is_person && line.text.trim() != prompt.trim()).count() == 0
        && said.iter().filter(|line| line.is_person).count() <= 1
}

struct Said {
    is_person: bool,
    text: String,
    ts: i64,
    /// The folder the chat was in, as its record says.
    place: Option<String>,
}

/// The requests of a chat and the last words of each finished turn, in order.
fn said(agent: Agent, record: &Path) -> Vec<Said> {
    let mut text = String::new();
    let read = fs::File::open(record).map(|file| {
        let mut bytes = Vec::new();
        let _ = file.take(RECORD_BYTES).read_to_end(&mut bytes);
        text = String::from_utf8_lossy(&bytes).into_owned();
    });
    if read.is_err() {
        return Vec::new();
    }
    let mut found: Vec<Said> = Vec::new();
    let mut last: Option<Said> = None;
    let mut place = None;
    let is_place = |line: &str| line.contains("\"session_meta\"") || line.contains("\"turn_context\"");
    for line in text.lines().filter(|line| is_place(line) || line.contains("\"user") || line.contains("\"assistant\"") || line.contains("\"agent_message\"")) {
        let Ok(entry) = serde_json::from_str::<Value>(line) else { continue };
        let ts = entry["timestamp"].as_str().and_then(transcript::millis).unwrap_or_default();
        if let Some(cwd) = entry["cwd"].as_str().or_else(|| entry["payload"]["cwd"].as_str()) {
            place = Some(cwd.to_owned());
        }
        let (is_person, words) = if agent == Agent::Codex {
            let kind = entry["payload"]["type"].as_str().unwrap_or_default();
            (kind == "user_message", entry["payload"]["message"].as_str().filter(|_| entry["type"] == "event_msg").unwrap_or_default().to_owned())
        } else {
            if ["isSidechain", "isMeta", "isCompactSummary"].iter().any(|key| entry[key] == true) {
                continue;
            }
            let content = &entry["message"]["content"];
            let blocks = content.as_array().map(Vec::as_slice).unwrap_or_default();
            let parts: Vec<&str> = blocks.iter().filter(|block| block["type"] == "text").filter_map(|block| block["text"].as_str()).collect();
            let is_person = entry["type"] == "user" && entry["origin"]["kind"].as_str().is_none_or(|kind| kind == "human");
            if entry["type"] == "user" && !is_person {
                continue;
            }
            (is_person, content.as_str().map_or_else(|| parts.join("\n"), str::to_owned))
        };
        let words = words.trim();
        if words.is_empty() || is_person && !is_from_person(words) {
            continue;
        }
        let line = Said { is_person, text: words.to_owned(), ts, place: place.clone() };
        if is_person {
            found.extend(last.take());
            found.push(line);
        } else {
            last = Some(line);
        }
    }
    // The turn at work has no last words yet.
    found
}

/// What of `said` may go to the project at `root`, which the chat has just reached. All of it when the chat was opened
/// there, or outside any project and began this one. Only the request at work when the chat had another project before
/// or this one is older. Nothing when the chat was opened in another project, or its record does not say where.
fn allowed(root: &Path, input: &Value, is_move: bool, mut said: Vec<Said>) -> Vec<Said> {
    let mut seen: HashMap<Option<String>, Place> = HashMap::new();
    let mut place = |line: &Said| *seen.entry(line.place.clone()).or_insert_with_key(|folder| Place::of(folder.as_deref(), root));
    let Some(opened) = said.first().map(&mut place).filter(|opened| *opened != Place::Other) else { return Vec::new() };
    let session = input["session_id"].as_str().unwrap_or_default();
    let had_another = is_move || link(session).is_some_and(|file| fs::read_to_string(file).is_ok_and(|other| Path::new(&other) != root))
        || opened == Place::Outside && said.iter().any(|line| place(line) == Place::Other);
    let began = store::db_path(root).and_then(|file| Ok(fs::metadata(file)?.created()?));
    if had_another || opened == Place::Outside && began.is_ok_and(|began| began < started(input)) {
        let last = said.iter().rposition(|line| line.is_person).unwrap_or_default();
        said.drain(..last);
    }
    // What was said outside is for the project that began there, and not for one the chat only came back to.
    said.retain(|line| place(line) == Place::Here || opened == Place::Outside && place(line) == Place::Outside);
    said
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Place {
    Here,
    Outside,
    Other,
}

impl Place {
    pub(crate) fn of(folder: Option<&str>, root: &Path) -> Self {
        let Some(folder) = folder.and_then(|folder| fs::canonicalize(folder).ok()) else { return Self::Other };
        match registry::project_above(&folder) {
            _ if folder == root => Self::Here,
            Some(project) if project == root => Self::Here,
            None if !registry::is_forgotten(&folder) => Self::Outside,
            _ => Self::Other,
        }
    }
}

/// Keeps what the chat said before it had a project, as far as it belongs there.
pub(crate) fn keep_said(store: &Store, agent: Agent, input: &Value, is_move: bool) -> Result<()> {
    let session = input["session_id"].as_str().unwrap_or_default();
    let Some(record) = record(input).filter(|_| !session.is_empty()) else { return Ok(()) };
    // The record is long, and is read for this once.
    if store.was_sent(session, KEPT)? {
        return Ok(());
    }
    let has_words = |store: &Store| -> Result<bool> {
        Ok(store.conn.query_row("SELECT EXISTS (SELECT 1 FROM events WHERE session = ?1 AND kind = 'prompt')", [session], |row| row.get(0))?)
    };
    if has_words(store)? {
        return store.mark_sent(session, KEPT).map(drop);
    }
    let said = allowed(&store.root, input, is_move, said(agent, record));
    if said.is_empty() {
        return store.mark_sent(session, KEPT).map(drop);
    }
    store.touch_session(session, agent.as_str())?;
    store.atomic(|| {
        // Several calls may bring the chat here at once.
        if has_words(store)? {
            return Ok(());
        }
        for line in &said {
            let text = digest::redact(&line.text);
            let id = store.add_event(&NewEvent {
                session: session.to_owned(),
                agent: agent.to_string(),
                kind: if line.is_person { "prompt" } else { "reply" }.to_owned(),
                tool: None,
                path: None,
                title: shorten(first_line(&text), TITLE_CHARS),
                body: text,
            })?;
            if line.ts > 0 {
                store.conn.execute("UPDATE events SET ts = ?2 WHERE id = ?1", params![id, line.ts])?;
            }
        }
        store.mark_sent(session, KEPT)?;
        Ok(())
    })
}

/// What an agent without hooks hears about the page of a project, with its first question to the memory.
pub fn on_page(store: &Store) -> Option<String> {
    if share::page::exists(&store.root) {
        return None;
    }
    if is_new(&store.root) {
        let text = first_step(&store.root)?;
        share::page::expect(&store.root).ok()?;
        return Some(text);
    }
    let text = offer(&store.root);
    // Nobody tells what this agent answers, so it hears it once.
    share::page::is_asked(&store.root).ok()?;
    text
}

/// The one question about the page of a project that was there before. A worktree has the files of another folder.
pub(crate) fn offer(root: &Path) -> Option<String> {
    (!root.join(".git").is_file()).then(|| share::page::offer(root)).flatten().map(|text| format!("Memorie: {text}"))
}

/// Whether the agent has asked for the page and its call is still waiting.
pub(crate) fn is_writing_page(input: &Value) -> bool {
    let steps = record(input).map(|record| transcript::steps(record, 1 << 20)).unwrap_or_default();
    steps.iter().any(|step| step.ok.is_none() && step.input["file_path"].as_str().is_some_and(|path| path.ends_with(registry::PAGE)))
}

/// Runs Memorie on its own, so that the agent does not wait.
pub(crate) fn run_apart(root: &Path, args: &[&str]) {
    let Ok(exe) = env::current_exe() else { return };
    // Tests run this code from programs of their own.
    if exe.file_stem().is_none_or(|name| name != "memorie") {
        return;
    }
    let mut command = Command::new(exe);
    command.args(args).arg(root).current_dir(root);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // The agent may end the group of its hook when the hook answers.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let _ = command.spawn();
}

/// Starts the tidying of a project in a process of its own, at most once a day.
pub fn tidy_apart(root: &Path) {
    if env::var_os("MEMORIE_KEEPER").is_none() && is_tidy_due(root) {
        run_apart(root, &["keeper", "--auto", "--project"]);
    }
}

fn is_tidy_due(root: &Path) -> bool {
    let Ok(stamp) = store::db_path(root).map(|file| file.with_file_name("tidied")) else { return false };
    let is_recent = fs::metadata(&stamp)
        .and_then(|found| found.modified())
        .is_ok_and(|at| at.elapsed().is_ok_and(|age| age < A_DAY));
    !is_recent && fs::write(&stamp, "").is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_passage_is_short_and_fits_the_agent() {
        let text = about(Agent::Claude);
        assert!(text.chars().count() < 700, "{}", text.chars().count());
        for part in ["memorie-light", "by itself", "new subagent for a new subject"] {
            assert!(text.contains(part), "{part}: {text}");
        }
        assert!(!about(Agent::Codex).contains("memorie-light"));
    }

    #[test]
    fn a_new_project_has_no_commits_and_no_files_of_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert!(is_new(root));
        fs::create_dir_all(root.join(".git/refs/heads")).unwrap();
        fs::create_dir_all(root.join("src/deep")).unwrap();
        fs::write(root.join(".DS_Store"), "x").unwrap();
        fs::write(root.join("CLAUDE.md"), "x").unwrap();
        // Claude Code leaves this one by itself.
        fs::create_dir(root.join(".claude")).unwrap();
        fs::write(root.join(".claude/.cc-writes"), "x").unwrap();
        assert!(is_new(root));
        fs::write(root.join(".git/refs/heads/main"), "x").unwrap();
        assert!(!is_new(root));
        fs::remove_file(root.join(".git/refs/heads/main")).unwrap();
        fs::write(root.join("src/deep/a.txt"), "x").unwrap();
        assert!(!is_new(root));
        assert!(is_new_since(root, SystemTime::now() - RECENT) && !is_new_since(root, SystemTime::now() + RECENT));
    }

    #[test]
    fn tidying_is_due_once_a_day() {
        let dir = tempfile::tempdir().unwrap();
        // The place of the stamp follows from the project; only its folder has to exist.
        let Ok(stamp) = store::db_path(dir.path()).map(|file| file.with_file_name("tidied")) else { return };
        assert!(!is_tidy_due(dir.path()), "no memory, nothing to tidy: {}", stamp.display());
    }

    #[test]
    fn reads_the_words_of_both_agents() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.jsonl");
        let line = |kind: &str, text: &str| json!({"type": kind, "message": {"content": [{"type": "text", "text": text}]}}).to_string();
        fs::write(&file, [line("user", "What is a shop?"), line("assistant", "Let me see"), line("assistant", "A place"), line("user", "Build one"),
            line("assistant", "On it")].join("\n")).unwrap();
        let words: Vec<_> = said(Agent::Claude, &file).into_iter().map(|line| (line.is_person, line.text)).collect();
        assert_eq!(words, [(true, "What is a shop?".to_owned()), (false, "A place".into()), (true, "Build one".into())]);
        let codex = |kind: &str, text: &str| json!({"type": "event_msg", "payload": {"type": kind, "message": text}}).to_string();
        fs::write(&file, [codex("user_message", "Build one"), codex("agent_message", "On it")].join("\n")).unwrap();
        assert!(is_first(Agent::Codex, &json!({"transcript_path": file}), "Build one"));
        assert!(!is_first(Agent::Codex, &json!({"transcript_path": file}), "And another"));
    }
}
