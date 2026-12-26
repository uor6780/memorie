//! What a chat or a subagent gets back when it was compacted, so that it goes on without reading everything again:
//! the words of who asked, the places it changed, its checks and what still runs. Plain code finds them in Claude
//! Code's own record. The summary is told what comes back, so it only has to hold the rest.
//!
//! No text of files is given back. In 113 real compactions 21% to 32% of what was read next had been read before, but
//! no choice of it was read again often enough to pay: 4,000 characters were wanted in at most 36% of cases.

use crate::{
    Agent,
    carry::one_line,
    handoff, install, note,
    savings::{self, Savings},
    transcript::{self, Chat, Step, is_from_person},
};
use anyhow::Result;
use digest::shorten;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};
use store::Store;

/// Every later call sends these again. Claude Code takes 10,000 characters from one hook.
const WORDS_CHARS: usize = 3_600;
/// The task of a subagent is all it has of the one who asked, so it may take most of the room.
const TASK_CHARS: usize = 6_500;
/// One message of the person that is longer is mostly something pasted.
const MESSAGE_CHARS: usize = 1_200;
/// All that comes back stays under this unless the words alone need more, and the facts always have LEAST_FACTS.
const ALL_CHARS: usize = 5_800;
const LEAST_FACTS: usize = 1_500;
const FILES: usize = 10;
const PLACES: usize = 5;
const READ: usize = 8;
const CHECKS: usize = 4;
const RUNNING: usize = 6;
const GIT_WAIT: Duration = Duration::from_millis(400);
/// A chat this large pays more for each step of a new job than a new chat does to begin it.
const LARGE: u64 = 150_000;
/// Fewer steps than this are no long job.
const LONG_JOB: usize = 30;

/// The rest of the instructions for the summary, after what comes back by itself.
const SUMMARY: &str = "Repeat none of it. Write only what it lacks and later work needs, one per line:
- the exact state of the work: what is done, what is half done and where, the next step;
- every rule, correction and decision still in force that is not in those words, word for word, with its reason;
- for each file that is still needed: its path and what you learned in it, with names, line numbers and exact values, so that it need not be read again;
- what failed, with its error, and what was ruled out;
- commands, ids, folders and variables that will be used again, in full.
Copy forward every still valid line of an earlier summary. At most 500 words. No analysis, no narration, no file contents.";

/// The words of who asked, and whether all of them are there.
struct Words {
    text: String,
    is_whole: bool,
}

/// One compaction, as a hook tells of it.
pub(crate) struct Compaction<'a> {
    pub store: &'a Store,
    pub session: &'a str,
    pub agent: Agent,
    pub input: &'a Value,
    pub cwd: &'a Path,
}

impl Compaction<'_> {
    fn subagent(&self) -> &str {
        self.input["agent_id"].as_str().unwrap_or_default()
    }

    fn record(&self) -> Option<PathBuf> {
        let path = self.input["transcript_path"].as_str().filter(|path| self.agent == Agent::Claude && !path.is_empty())?;
        record(Path::new(path), self.subagent())
    }

    /// PreCompact: saves the state, and returns how to write the summary. Without a record it is as it was.
    pub(crate) fn before(&self) -> Result<String> {
        let (record, of_subagent) = (self.record(), !self.subagent().is_empty());
        let saved = self.save(record.as_deref());
        if of_subagent {
            return Ok(record.and_then(|record| before(&record, true)).unwrap_or_default());
        }
        let note = note::before_compaction(self.store, self.input)?;
        let Some(told) = record.and_then(|record| before(&record, false)) else {
            if note.is_empty() {
                saved?;
            }
            return Ok(if note.is_empty() && self.agent == Agent::Claude { PLAIN.to_owned() } else { note });
        };
        let note = note.split_once("<note>").map(|(_, note)| format!("\nThis note comes back too, so repeat none of it:\n<note>{note}"));
        Ok(told + &note.unwrap_or_default())
    }

    /// SessionStart with the source `compact`: what comes back.
    pub(crate) fn after(&self) -> Option<String> {
        let (record, of_subagent) = (self.record(), !self.subagent().is_empty());
        let full = self.last_saved().or_else(|| self.save(record.as_deref()).ok().flatten());
        let text = record.and_then(|record| after(&record, of_subagent, full));
        if of_subagent {
            return text;
        }
        let has_note = note::before_compaction(self.store, self.input).is_ok_and(|text| !text.is_empty());
        let note = if has_note { note::after_compaction(self.store, self.input).ok() } else { None };
        match (note, text) {
            (Some(note), Some(text)) => Some(format!("{note}\n{text}")),
            (Some(note), None) => Some(note),
            (None, Some(text)) => Some(text),
            (None, None) => full.map(handoff::told).or_else(|| note::after_compaction(self.store, self.input).ok()),
        }
    }

    fn save(&self, record: Option<&Path>) -> Result<Option<i64>> {
        handoff::capture(self.store, self.session, self.agent.as_str(), record, self.cwd, self.subagent())
    }

    fn last_saved(&self) -> Option<i64> {
        handoff::last(self.store, self.session, self.subagent()).ok().flatten()
    }
}

/// How to write the summary when there is no record to give anything back from.
const PLAIN: &str = "Override the default sections. First the user's goal, every rule and every decision still in force, word for word. \
Then only what later work needs, one per line: facts found, with exact values and names; what failed, with its error; what is \
done; the next step. Copy forward every still valid line of an earlier summary. The rules and decisions as long as they need, \
the rest in at most 350 words. No analysis, no narration, no file contents.";

/// How to write the summary. `record` is the one of this chat or subagent.
fn before(record: &Path, of_subagent: bool) -> Option<String> {
    let chat = read(record, of_subagent);
    let words = words(&chat, of_subagent)?;
    let who = if of_subagent { "the task and later messages from the agent that called you" } else { "the user's messages" };
    let which = if words.is_whole {
        format!("{who}, word for word")
    } else if of_subagent {
        "the beginning and the end of the task and the latest messages from the agent that called you, but not all".to_owned()
    } else {
        "the user's first and latest messages, but not those between, so write down what still holds of those".to_owned()
    };
    Some(format!(
        "Override the default sections. After this compaction these come back by themselves: {which}; the files changed, with the lines; the last checks; what runs in the background. {SUMMARY}"
    ))
}

/// What comes back. `full` is the event with the whole saved state.
fn after(record: &Path, of_subagent: bool, full: Option<i64>) -> Option<String> {
    let chat = read(record, of_subagent);
    let words = words(&chat, of_subagent)?;
    let mut text = if of_subagent {
        "Memorie: what you had before this compaction, from the record. Your task, as the agent that called you wrote it:\n".to_owned()
    } else {
        "Memorie: what this chat had before the compaction, from the record. The user's own words, oldest first; a later one wins:\n".to_owned()
    };
    text += &words.text;
    let all = full.map(|id| format!("Everything else asked, changed, run and read: `memorie show {id}`. ")).unwrap_or_default();
    let end = format!("\n{all}Exact earlier output: memory_search, or grep -o with a narrow pattern in the transcript that the summary names. Open a file again only at the lines you need.");
    text += &facts(&chat, ALL_CHARS.saturating_sub(chars(&text) + chars(&end)).max(LEAST_FACTS));
    text += &end;
    Some(text)
}

/// The record of the one that is compacted: a hook of a subagent names the record of its chat.
fn record(chat: &Path, agent_id: &str) -> Option<PathBuf> {
    if agent_id.is_empty() {
        return Some(chat.to_owned());
    }
    if !agent_id.chars().all(|letter| letter.is_ascii_alphanumeric() || "-_".contains(letter)) {
        return None;
    }
    let name = format!("agent-{agent_id}.jsonl");
    if chat.file_name().is_some_and(|known| known == name.as_str()) {
        return Some(chat.to_owned());
    }
    // Those of a workflow are in folders of their own.
    let mut folders = vec![(chat.with_extension("").join("subagents"), 0)];
    while let Some((folder, depth)) = folders.pop() {
        let path = folder.join(&name);
        if path.is_file() {
            return Some(path);
        }
        if depth < 3 {
            let inside = fs::read_dir(&folder).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| path.is_dir());
            folders.extend(inside.map(|path| (path, depth + 1)));
        }
    }
    None
}

/// Only for the chat whose record it is, so it takes every line. What is kept goes through `handoff`.
fn read(record: &Path, of_subagent: bool) -> Chat {
    if of_subagent { transcript::read_subagent(record, None) } else { transcript::read_both_ends(record, false, transcript::TAIL_BYTES, None) }
}

fn chars(text: &str) -> usize {
    text.chars().count()
}

/// A message in lines that cannot pass for one of Memorie's.
fn quoted(text: &str) -> String {
    text.trim().split(digest::BREAKS).map(|line| format!("> {line}\n")).collect()
}

fn words(chat: &Chat, of_subagent: bool) -> Option<Words> {
    // The same words twice say nothing new; the last time counts.
    let mut seen = HashSet::new();
    let mut said: Vec<&str> = chat.heard.iter().rev().map(|heard| heard.text.trim()).filter(|text| seen.insert(*text)).collect();
    said.reverse();
    let (first, later) = said.split_first()?;
    let mut is_whole = !chat.is_cut;
    let first = if of_subagent {
        is_whole &= chars(first) <= TASK_CHARS;
        quoted(&ends(first, TASK_CHARS))
    } else {
        is_whole &= chars(first) <= MESSAGE_CHARS;
        quoted(&ends(first, MESSAGE_CHARS))
    };
    let most = if of_subagent { 1_500 } else { WORDS_CHARS };
    let mut room = most.saturating_sub(if of_subagent { 0 } else { chars(&first) });
    let mut kept = Vec::new();
    for text in later.iter().rev() {
        let text = quoted(&ends(text, MESSAGE_CHARS));
        if chars(&text) > room {
            break;
        }
        room -= chars(&text);
        kept.push(text);
    }
    is_whole &= later.iter().all(|text| chars(text) <= MESSAGE_CHARS) && kept.len() == later.len();
    let left = later.len() - kept.len();
    let gap = if chat.is_cut {
        "[messages between may be only in the record]\n".to_owned()
    } else if left > 0 { format!("[{left} messages between are only in the record]\n") } else { String::new() };
    kept.reverse();
    let later = kept.iter().map(|text| format!("Then:\n{text}")).collect::<String>();
    Some(Words { text: format!("{first}{gap}{later}"), is_whole })
}

/// The text, or its beginning and its end when it is longer.
fn ends(text: &str, most: usize) -> String {
    let size = chars(text);
    if size <= most {
        return text.to_owned();
    }
    let start: String = text.chars().take(most / 2).collect();
    let end: String = text.chars().skip(size - most / 2).collect();
    format!("{start}\n[... {} characters are only in the record ...]\n{end}", size - most / 2 * 2)
}

/// The facts in whole lines, the most useful first, while there is room.
fn facts(chat: &Chat, room: usize) -> String {
    let changed = changed(&chat.steps);
    let known: HashSet<&Path> = changed.iter().map(|file| file.path.as_path()).collect();
    let read: Vec<_> = looked(&chat.steps).into_iter().filter(|(path, _)| !known.contains(path.as_path())).take(READ).collect();
    let folder = shared(known.iter().copied().chain(read.iter().map(|(path, _)| path.as_path())));
    let start = folder.as_ref().map(|folder| format!("{}/", folder.display())).unwrap_or_default();
    let short = |place: &str| place.strip_prefix(&start).unwrap_or(place).to_owned();
    let mut text = String::new();
    let mut list = |heading: &str, lines: Vec<String>| {
        if !lines.is_empty() {
            text += &format!("{heading}\n");
            text.extend(lines.iter().map(|line| format!("- {}\n", one_line(line))));
        }
    };
    let from = folder.map(|folder| format!(" (paths from {})", folder.display())).unwrap_or_default();
    list(&format!("Files changed, the last first, with the lines that differ from the last commit now{from}:"), places(&changed).iter().map(|place| short(place)).collect());
    list("Last checks:", checks(&chat.steps, changed.iter().map(|file| file.ts).max().unwrap_or_default()));
    list("Still running in the background when last heard of:", running(chat));
    if let Some(todos) = &chat.todos {
        let open = todos.lines().filter(|line| !line.starts_with("[x]")).take(12).map(|line| shorten(line, 160)).collect();
        list("Open on your list of tasks:", open);
    }
    let read: Vec<String> = read.iter().map(|(path, lines)| short(&format!("{}{lines}", path.display()))).collect();
    if !read.is_empty() {
        text += &format!("Read last, not changed{}: {}\n", if changed.is_empty() { from.as_str() } else { "" }, one_line(&read.join(", ")));
    }
    within(&text, room)
}

/// The whole lines that fit.
fn within(text: &str, room: usize) -> String {
    let mut used = 0;
    text.split_inclusive('\n').take_while(|line| {
        used += chars(line);
        used <= room
    }).collect()
}

/// The folder that shortens these paths most when it is told once.
fn shared<'a>(paths: impl Iterator<Item = &'a Path>) -> Option<PathBuf> {
    let mut inside: HashMap<&Path, usize> = HashMap::new();
    for path in paths {
        for folder in path.ancestors().skip(1).filter(|folder| folder.parent().is_some()) {
            *inside.entry(folder).or_default() += 1;
        }
    }
    let (folder, count) = inside.into_iter().max_by_key(|(folder, count)| ((count - 1) * folder.as_os_str().len(), *folder))?;
    (count > 1).then(|| folder.to_owned())
}

/// A file the chat changed.
struct Changed {
    path: PathBuf,
    ts: i64,
}

/// The last ones first. What a command wrote is known by the time of the file.
fn changed(steps: &[Step]) -> Vec<Changed> {
    let mut found: Vec<Changed> = Vec::new();
    for step in steps.iter().rev().filter(|step| step.ok != Some(false)) {
        let named = if step.tool == "Bash" {
            let command = step.input["command"].as_str().unwrap_or_default();
            if handoff::only_looks(command) { Vec::new() } else { paths(command, &step.cwd) }
        } else {
            crate::tools::changes(&step.tool, &step.input).into_iter().map(|change| Path::new(&step.cwd).join(change.path)).collect()
        };
        for path in named {
            if found.iter().any(|known| known.path == path) {
                continue;
            }
            let written = fs::metadata(&path).ok().filter(|about| about.is_file()).and_then(|about| about.modified().ok());
            let Some(written) = written.and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map(|time| time.as_millis() as i64) else { continue };
            // A command may only have read it.
            if step.tool != "Bash" || step.ts > 0 && written >= step.ts - 2_000 {
                found.push(Changed { path, ts: written });
            }
        }
        if found.len() >= FILES {
            break;
        }
    }
    found.truncate(FILES);
    found
}

/// The files that a command names, from the folder where it runs. It knows `cd` and plain variables.
fn paths(command: &str, cwd: &str) -> Vec<PathBuf> {
    let mut folder = PathBuf::from(cwd);
    let mut values: HashMap<String, String> = HashMap::new();
    let mut found = Vec::new();
    let mut after_cd = false;
    for word in command.split(|c: char| c.is_whitespace() || "\"'`();|&<>,[]".contains(c)).filter(|word| !word.is_empty()) {
        if let Some((name, value)) = word.split_once('=')
            && !name.is_empty()
            && name.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
        {
            values.insert(name.to_owned(), expand(value, &values));
            continue;
        }
        if word == "cd" {
            after_cd = true;
            continue;
        }
        let word = expand(word.trim_end_matches([':', '.']), &values);
        let path = folder.join(&word);
        if after_cd {
            after_cd = false;
            if path.is_dir() {
                folder = path;
            }
            continue;
        }
        let has_end = Path::new(&word).extension().is_some_and(|end| end.len() <= 6);
        if has_end && word.len() < 400 && path.is_file() && !found.contains(&path) {
            found.push(path);
        }
    }
    found
}

fn expand(word: &str, values: &HashMap<String, String>) -> String {
    let mut word = word.to_owned();
    if word.contains('$') {
        // The longest first: `$DIR` is not `$D` and `IR`.
        let mut names: Vec<_> = values.iter().collect();
        names.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
        for (name, value) in names {
            word = word.replace(&format!("${{{name}}}"), value).replace(&format!("${name}"), value);
        }
    }
    match (word.strip_prefix("~/"), std::env::var("HOME")) {
        (Some(rest), Ok(home)) => format!("{home}/{rest}"),
        _ => word,
    }
}

/// Each file with the places that are not committed yet, as Git knows them, whatever wrote them.
fn places(changed: &[Changed]) -> Vec<String> {
    let until = Instant::now() + GIT_WAIT;
    let mut repositories: Vec<(PathBuf, Vec<&Path>)> = Vec::new();
    for Changed { path, .. } in changed {
        let Some(root) = path.ancestors().skip(1).find(|folder| folder.join(".git").exists()) else { continue };
        match repositories.iter_mut().find(|(known, _)| known == root) {
            Some((_, files)) => files.push(path),
            None => repositories.push((root.to_owned(), vec![path])),
        }
    }
    let answers: Vec<_> = repositories.into_iter().take(4).map(|(root, files)| (git_places(&root, &files), root)).collect();
    let mut known: HashMap<PathBuf, String> = HashMap::new();
    for (answer, root) in answers {
        let text = answer.recv_timeout(until.saturating_duration_since(Instant::now())).unwrap_or_default();
        known.extend(hunks(&text).into_iter().map(|(path, places)| (root.join(path), places)));
    }
    changed.iter().map(|file| match known.get(&file.path) {
        Some(places) => format!("{}:{places}", file.path.display()),
        None => file.path.display().to_string(),
    }).collect()
}

/// Reads only, and starts no program that the repository names.
fn git_places(root: &Path, files: &[&Path]) -> mpsc::Receiver<String> {
    let (send, receive) = mpsc::channel();
    let mut command = Command::new("git");
    command
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false", "-c", "core.quotePath=false", "-C"]).arg(root)
        .args(["diff", "HEAD", "-U0", "--no-color", "--no-ext-diff", "--no-textconv", "--no-renames", "--src-prefix=a/", "--dst-prefix=b/", "--"])
        .args(files)
        .stdin(Stdio::null()).stderr(Stdio::null());
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
        command.env_remove(name);
    }
    thread::spawn(move || send.send(command.output().map(|found| String::from_utf8_lossy(&found.stdout).into_owned()).unwrap_or_default()));
    receive
}

/// `120-140 (fn total), 300` for each file of a diff without context.
fn hunks(diff: &str) -> Vec<(String, String)> {
    let mut files: Vec<(String, Vec<String>)> = Vec::new();
    let mut is_head = false;
    for line in diff.lines() {
        if line.starts_with("diff --git ") {
            is_head = true;
        } else if let Some(path) = line.strip_prefix("+++ b/").filter(|_| is_head) {
            files.push((path.trim_end_matches('\t').to_owned(), Vec::new()));
        } else if let Some(rest) = line.strip_prefix("@@ ") {
            is_head = false;
            let Some((_, places)) = files.last_mut() else { continue };
            let Some((numbers, within)) = rest.split_once(" @@") else { continue };
            let new = numbers.split(' ').find_map(|part| part.strip_prefix('+')).unwrap_or_default();
            let (from, count) = new.split_once(',').unwrap_or((new, "1"));
            let (Ok(from), Ok(count)) = (from.parse::<u64>(), count.parse::<u64>()) else { continue };
            let lines = if count > 1 { format!("{from}-{}", from + count - 1) } else { from.to_string() };
            let within = shorten(within.trim(), 50);
            let is_same = !within.is_empty() && places.last().is_some_and(|last: &String| last.ends_with(&format!("({within})")));
            places.push(if within.is_empty() || is_same { lines } else { format!("{lines} ({within})") });
        }
    }
    files.into_iter().filter(|(_, places)| !places.is_empty()).map(|(path, mut places)| {
        let more = places.len().saturating_sub(PLACES);
        // The last places of a file say no more than the first, but all of them say how much there is.
        places.truncate(PLACES);
        (path, places.join(", ") + &if more > 0 { format!(" and {more} more") } else { String::new() })
    }).collect()
}

/// The last result of each check, the newest first.
fn checks(steps: &[Step], changed: i64) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut lines = Vec::new();
    for step in steps.iter().rev().filter(|step| step.tool == "Bash" && step.ok.is_some()) {
        let command = step.input["command"].as_str().unwrap_or_default();
        if !digest::is_check(command) {
            continue;
        }
        let (names, _) = digest::run_names(command);
        let name = names.join(" && ");
        if name.is_empty() || !seen.insert(name.clone()) {
            continue;
        }
        let state = match digest::judge(command, &step.result, step.ok).ok {
            Some(true) => "passed",
            Some(false) => "FAILED",
            None => "ran, result not clear",
        };
        let old = if step.ts > 0 && changed > step.ts + 1_000 { "; files changed after it" } else { "" };
        lines.push(format!("{state}: `{}`{old}", shorten(&digest::redact(&name), 200)));
        if lines.len() == CHECKS {
            break;
        }
    }
    lines
}

/// Commands and agents that nobody said are over.
fn running(chat: &Chat) -> Vec<String> {
    let stopped: HashSet<&str> = chat.steps.iter().filter(|step| step.tool == "TaskStop" || step.tool == "KillShell")
        .filter_map(|step| step.input["task_id"].as_str().or_else(|| step.input["shell_id"].as_str())).collect();
    let mut lines = Vec::new();
    for step in chat.steps.iter().rev().filter(|step| step.ok == Some(true)) {
        let mark = match step.tool.as_str() {
            "Bash" => "running in background with ID: ",
            "Agent" | "Task" => "agentId: ",
            "Monitor" => "task ",
            _ => continue,
        };
        let Some((_, rest)) = step.result.split_once(mark) else { continue };
        // An agent that was waited for tells its id too, with its answer.
        if mark == "agentId: " && !step.result.contains("launched") {
            continue;
        }
        let id: String = rest.chars().take_while(|letter| letter.is_ascii_alphanumeric() || "-_".contains(*letter)).collect();
        if id.is_empty() || stopped.contains(id.as_str()) || chat.finished.contains(&id) {
            continue;
        }
        let what = ["description", "command"].iter().find_map(|key| step.input[key].as_str()).unwrap_or_default();
        lines.push(format!("{} {id}: {}", step.tool, shorten(&digest::redact(what), 140)));
        if lines.len() == RUNNING {
            break;
        }
    }
    lines
}

/// The files read last, with the lines.
fn looked(steps: &[Step]) -> Vec<(PathBuf, String)> {
    let mut found: Vec<(PathBuf, String)> = Vec::new();
    for step in steps.iter().rev().filter(|step| step.ok == Some(true)) {
        let mut add = |path: PathBuf, lines: String| {
            if !found.iter().any(|(known, _)| *known == path) {
                found.push((path, lines));
            }
        };
        if step.tool == "Read" {
            let from = step.input["offset"].as_u64().unwrap_or(1).max(1);
            let lines = match step.input["limit"].as_u64() {
                Some(count) => format!(":{from}-{}", from.saturating_add(count) - 1),
                None if from > 1 => format!(":{from}-end"),
                None => String::new(),
            };
            add(Path::new(&step.cwd).join(step.input["file_path"].as_str().unwrap_or_default()), lines);
        } else if step.tool == "Bash" {
            let command = step.input["command"].as_str().unwrap_or_default();
            if handoff::only_looks(command) && (command.contains("cat ") || command.contains("sed -n")) {
                paths(command, &step.cwd).into_iter().rev().for_each(|path| add(path, String::new()));
            }
        }
        if found.len() >= READ * 2 {
            break;
        }
    }
    found
}

/// The mark in the memory of the one time a chat hears of it.
const TOLD: &str = "relay:new-chat";
/// A shorter record holds no large chat.
const LEAST_BYTES: u64 = 300_000;
/// Read while the person waits.
const JOB_BYTES: u64 = 6 << 20;

/// `new_chat`, once in a chat, and never with the savings turned off.
pub(crate) fn hint(store: &Store, session: &str, record: &Path, prompt: &str) -> Option<String> {
    // What was sent to the session itself is forgotten when it is compacted.
    let chat = format!("{session}#{TOLD}");
    if fs::metadata(record).ok()?.len() < LEAST_BYTES || store.was_sent(&chat, TOLD).ok()? {
        return None;
    }
    if savings::is_off(&install::claude_settings().ok()?, &Savings::default()).ok()? {
        return None;
    }
    let told = new_chat(record, prompt)?;
    store.mark_sent(&chat, TOLD).ok()?.then_some(told)
}

/// For the first request of another job in a large chat: Claude may say that a new chat would carry it on for
/// fewer tokens. Only when the job before it was long and is over, and the request names nothing of it.
fn new_chat(record: &Path, prompt: &str) -> Option<String> {
    let chat = transcript::read_end(record, JOB_BYTES, None);
    // A question of the agent waits for this very answer.
    let is_over = !chat.last_words.trim_end().ends_with('?');
    let is_open = chat.todos.as_deref().is_some_and(|todos| todos.lines().any(|line| !line.starts_with("[x]")));
    if chat.size < LARGE || chat.steps.len() < LONG_JOB || !is_over || is_open || !running(&chat).is_empty() || !is_other(&chat, prompt) {
        return None;
    }
    Some(format!(
        "Memorie: this chat is large (about {}k tokens, sent again with every step) and this looks like a different job. If it is, do it here as asked, \
         and at the end add one short sentence for the user, in their language: a new chat would carry on with a job like this for fewer tokens, and Memorie \
         brings what it needs. If it goes on with the earlier work, say nothing of this.",
        chat.size / 1_000
    ))
}

/// Whether the request shares no name with what the chat was about. A short one, such as "go on", never says so.
fn is_other(chat: &Chat, prompt: &str) -> bool {
    let words = |text: &str| -> HashSet<String> {
        text.split(|c: char| !c.is_alphanumeric()).filter(|word| word.chars().count() > 4).map(str::to_lowercase).collect()
    };
    let asked = words(prompt);
    if asked.len() < 6 || !is_from_person(prompt) {
        return false;
    }
    let mut known: HashSet<String> = chat.heard.iter().filter(|heard| heard.text.trim() != prompt.trim()).flat_map(|heard| words(&heard.text)).collect();
    known.extend(words(&chat.last_words));
    for step in chat.steps.iter().rev().take(200) {
        let input: &Value = &step.input;
        for key in ["file_path", "description", "command"] {
            known.extend(input[key].as_str().map(|text| words(&shorten(text, 400))).unwrap_or_default());
        }
    }
    asked.intersection(&known).count() * 6 <= asked.len()
}

#[cfg(test)]
#[path = "relay_tests.rs"]
mod tests;
