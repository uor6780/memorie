//! Reads local transcripts into a compact shape: numbers and tool names only,
//! never the text of a conversation.

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use serde::Deserialize;
use serde_json::Value;

use crate::totals::{READ, READ_LOW};

/// Characters counted for one image, about 1,500 tokens.
const IMAGE_CHARS: usize = 6_000;

/// The first sentence of the light agent Memorie installs, as Claude Code notes it in the
/// transcript. The name is not enough: until 0.1.2 it was that of a built-in.
pub const LIGHT_MARK: &str = "You work on one delegated task for the agent that called you.";
/// The first sentence of Memorie's own `general-purpose`, which has every tool.
pub const WHOLE_MARK: &str = "You do one delegated task, with every tool of the session.";
/// How a light agent asks for one with every tool.
pub const HANDED_BACK: &str = "NEEDS_FULL_AGENT:";
/// Beginnings of the texts Memorie's hooks add to a chat.
const OWN_TEXTS: [&str; 3] = ["<memorie>", "Memorie: ", "Each turn resends the whole conversation"];
/// What a new chat gets from the ones before it. A word about a shared map may come first.
const CARRIED: &str = "<memorie-carry-on>\n";
/// The line above a file that came whole with it, after its name.
const GIVEN: &str = " (whole file)";
const OWN_TOOLS: &str = "mcp__memorie__";
/// What the hook writes at the end of an output it shortened.
const SHORTENED: &str = "[shortened by Memorie; full output: memorie show ";

/// One model call, with the usage the provider reported.
#[derive(Debug, Default, Clone)]
pub struct Call {
    pub id: String,
    /// Seconds when its first and last lines were written, 0 if unknown.
    pub began: f64,
    pub ended: f64,
    pub input: f64,
    pub cache_write: f64,
    pub cache_write_1h: f64,
    pub cache_read: f64,
    pub output: f64,
    /// Results that arrived since the previous call: tool name and characters.
    pub results: Vec<(String, usize)>,
    /// Characters of prompts and other user text since the previous call.
    pub user_chars: usize,
    /// Tools this call asked for: name and characters of its input.
    pub tools: Vec<(String, usize)>,
    pub text_chars: usize,
    /// Every tool this call asked for only reads.
    pub read_only: bool,
    /// The context was compacted just before this call.
    pub compacted: bool,
    /// Claude Code did it by itself, when the chat had these tokens.
    pub auto: Option<f64>,
    /// When, in seconds, 0 if unknown.
    pub compacted_at: f64,
    /// Reminders, hooks or other attachments arrived with the results.
    pub attached: bool,
    /// Characters Memorie added since the previous call: what its hooks said,
    /// what its tools answered and how its tools and skills are listed.
    pub own_chars: usize,
    /// Characters this call wrote to use Memorie.
    pub own_input: usize,
    /// It did nothing but use Memorie, so without it there would be no call.
    pub only_own: bool,
    /// Characters of each command output that Memorie shortened, as shown.
    pub shortened: Vec<usize>,
    /// Its model reads the cache at half the usual price.
    pub cheap_reads: bool,
    /// Not counted: already seen in another transcript, or older than the days
    /// asked for. It stays because later calls carry its context.
    pub skipped: bool,
}

impl Call {
    pub fn context(&self) -> f64 {
        self.input + self.cache_write + self.cache_read
    }

    /// What a token read from the cache costs, against one of plain input.
    pub fn read_price(&self) -> f64 {
        if self.cheap_reads { READ_LOW } else { READ }
    }

    /// Part of its cache writes that lasts an hour.
    pub fn hour_share(&self) -> f64 {
        if self.cache_write > 0.0 { (self.cache_write_1h / self.cache_write).min(1.0) } else { 0.0 }
    }
}

/// One transcript: a conversation or a subagent, each with its own context.
#[derive(Debug, Default)]
pub struct Session {
    pub calls: Vec<Call>,
    pub subagent: bool,
    /// Its type, for a subagent.
    pub agent: String,
    /// Its last model.
    pub model: String,
    /// Characters of each real compaction summary.
    pub summaries: Vec<usize>,
    /// It began with the instructions of Memorie's light agent.
    pub light: bool,
    /// It began with those of Memorie's agent that has every tool, like the built-in one it replaces.
    pub whole: bool,
    /// It stopped for lack of a tool, so an agent with all of them did it again.
    pub handed_back: bool,
    /// Ids of the calls that started other agents.
    pub launched: Vec<String>,
    /// Characters of the definitions of Memorie's tools, sent with every call.
    pub own_tools: usize,
    /// Id of the chat, also in the transcripts of its subagents.
    pub chat: String,
}

impl Session {
    pub fn counted(&self) -> impl Iterator<Item = &Call> {
        self.calls.iter().filter(|call| !call.skipped)
    }
}

#[derive(Debug, Default)]
pub struct Loaded {
    pub sessions: Vec<Session>,
    pub bad_lines: usize,
}

#[derive(Deserialize)]
struct Line {
    #[serde(rename = "type", default)]
    kind: Value,
    #[serde(default)]
    subtype: Value,
    #[serde(default, rename = "isCompactSummary")]
    summary: Value,
    #[serde(default, rename = "compactMetadata")]
    compaction: Value,
    #[serde(default)]
    message: Value,
    #[serde(default)]
    timestamp: Value,
    #[serde(default)]
    attachment: Value,
    #[serde(default)]
    shape: Value,
    #[serde(default, rename = "sessionId")]
    chat: Value,
}

/// Folder name Claude Code gives to a project path.
pub fn folder_name(path: &Path) -> String {
    path.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// Whether a folder of transcripts belongs to a temporary project: tests and
/// benchmarks, which say nothing about how the user works.
pub fn is_temporary(folder: &str) -> bool {
    let own = std::env::temp_dir();
    let own = [own.canonicalize().ok(), Some(own)].into_iter().flatten().map(|dir| folder_name(&dir));
    let known = ["-tmp", "-private-tmp", "-var-tmp", "-private-var-tmp", "-var-folders", "-private-var-folders"];
    known
        .into_iter()
        .map(str::to_string)
        .chain(own)
        .filter_map(|start| folder.strip_prefix(start.trim_end_matches('-')))
        .any(|rest| rest.is_empty() || rest.starts_with('-'))
        || folder.contains("-AppData-Local-Temp-")
}

/// The moment `days` ago.
pub fn days_ago(days: u64) -> SystemTime {
    SystemTime::now()
        .checked_sub(Duration::from_secs(days.saturating_mul(86_400)))
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// Transcripts changed after `since`, oldest first. They can hold older calls.
/// Those of temporary projects are left out unless one is asked for.
pub fn transcripts(root: &Path, since: SystemTime, project: Option<&Path>) -> Vec<PathBuf> {
    let start = match project {
        Some(dir) => {
            let full = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
            root.join(folder_name(&full))
        }
        None => root.to_path_buf(),
    };
    let mut found = Vec::new();
    let mut open = vec![start];
    while let Some(dir) = open.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                let temporary = project.is_none()
                    && dir == root
                    && is_temporary(&entry.file_name().to_string_lossy());
                if !temporary {
                    open.push(path);
                }
            } else if kind.is_file()
                && path.extension().is_some_and(|e| e == "jsonl")
                && let Ok(changed) = entry.metadata().and_then(|m| m.modified())
                && changed >= since
            {
                found.push((changed, path));
            }
        }
    }
    found.sort();
    found.into_iter().map(|(_, path)| path).collect()
}

/// Reads the files with a few threads. Calls before `since` and calls seen in
/// more than one file are kept but not counted.
pub fn load(files: &[PathBuf], since: SystemTime) -> Loaded {
    let since = since.duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |t| t.as_secs_f64());
    let mut loaded = Loaded::default();
    let mut seen = HashSet::new();
    for (file, read) in files.iter().zip(parse(files)) {
        let Some((mut session, bad)) = read else { continue };
        if session.subagent {
            session.agent = agent_type(file).unwrap_or_else(|| "unknown".into());
        }
        loaded.bad_lines += bad;
        for call in &mut session.calls {
            // A call without a time cannot be shown to be old.
            let old = call.began > 0.0 && call.began < since;
            call.skipped = !seen.insert(call.id.clone()) || old;
        }
        if session.counted().next().is_some() {
            loaded.sessions.push(session);
        }
    }
    loaded
}

/// What Claude Code notes next to the transcript of a subagent.
fn agent_type(transcript: &Path) -> Option<String> {
    let about: Value = serde_json::from_slice(&std::fs::read(transcript.with_extension("meta.json")).ok()?).ok()?;
    Some(about.get("agentType")?.as_str()?.to_owned())
}

/// Each file parsed, in the same order; `None` if it cannot be opened.
pub fn parse(files: &[PathBuf]) -> Vec<Option<(Session, usize)>> {
    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = files.get(at) else { break };
                    // A file that cannot be opened is skipped, like a bad line.
                    if let Ok(file) = File::open(path) {
                        let mut read = session(BufReader::with_capacity(1 << 20, file));
                        read.0.subagent = path.components().any(|c| c.as_os_str() == "subagents");
                        done.lock().unwrap_or_else(|e| e.into_inner()).push((at, read));
                    }
                }
            });
        }
    });
    let mut all: Vec<_> = files.iter().map(|_| None).collect();
    for (at, read) in done.into_inner().unwrap_or_else(|e| e.into_inner()) {
        all[at] = Some(read);
    }
    all
}

/// Context of the first model call of a transcript, without reading the rest.
pub fn start(path: &Path) -> Option<f64> {
    start_after(path, 1)
}

/// The same, or nothing if it made fewer calls than `calls`.
pub fn start_after(path: &Path, calls: usize) -> Option<f64> {
    let mut first = None;
    let mut ids: Vec<String> = Vec::new();
    let mut from = BufReader::new(File::open(path).ok()?);
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        if from.read_until(b'\n', &mut buffer).ok()? == 0 {
            return None;
        }
        let Ok(line) = serde_json::from_slice::<Line>(&buffer) else {
            continue;
        };
        if let Some(usage) = line.message.get("usage").filter(|_| line.kind == "assistant") {
            let context: f64 =
                ["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens"]
                    .iter()
                    .filter_map(|key| usage.get(key).and_then(Value::as_f64))
                    .sum();
            let id = line.message["id"].as_str().unwrap_or_default();
            if context > 0.0 && !ids.iter().any(|known| known == id) {
                first = first.or(Some(context));
                ids.push(id.to_string());
                if ids.len() >= calls {
                    return first;
                }
            }
        }
    }
}

/// Parses one transcript, line by line. Returns how many lines were unreadable.
pub fn session(mut from: impl BufRead) -> (Session, usize) {
    let mut out = Session::default();
    let mut names = std::collections::HashMap::<String, String>::new();
    let mut place = std::collections::HashMap::<String, usize>::new();
    let mut own = HashSet::<String>::new();
    let mut next = Call::default();
    // Files that came whole with the first request: name, characters and the call that got them.
    let mut given = Vec::<(String, usize, usize)>::new();
    let mut stood_in = Vec::<(usize, usize)>::new();
    let mut bad = 0;
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        match from.read_until(b'\n', &mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if buffer.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let Ok(line) = serde_json::from_slice::<Line>(&buffer) else {
            bad += 1;
            continue;
        };
        if out.chat.is_empty() && let Some(chat) = line.chat.as_str() {
            out.chat = chat.to_string();
        }
        if line.subtype == "compact_boundary" {
            next.compacted = true;
            next.auto = line.compaction["preTokens"].as_f64().filter(|_| line.compaction["trigger"] == "auto");
            next.compacted_at = line.timestamp.as_str().and_then(seconds).unwrap_or(0.0);
        }
        if line.kind == "attachment" {
            next.attached = true;
            next.own_chars += own_chars(&line.attachment);
            given.extend(files_given(&line.attachment).map(|(file, size)| (file, size, out.calls.len())));
            if line.attachment.get("type").is_some_and(|kind| kind == "prompt_snapshot") {
                // One that began with the usual start and was resumed as light did not start smaller.
                let begins = !out.calls.iter().any(|call| call.context() > 0.0);
                out.light |= begins && holds(&line.attachment["systemPrompt"], LIGHT_MARK);
                out.whole |= begins && holds(&line.attachment["systemPrompt"], WHOLE_MARK);
            }
        }
        if line.kind == "api-request-shape" {
            out.own_tools = list(&line.shape["tools"])
                .filter(|tool| tool["name"].as_str().is_some_and(|name| name.starts_with(OWN_TOOLS)))
                .map(|tool| tool.to_string().chars().count())
                .sum();
        }
        let blocks = line.message.get("content");
        if line.kind == "assistant" {
            let usage = line.message.get("usage");
            let id = line.message.get("id").and_then(Value::as_str);
            let (Some(usage), Some(id)) = (usage, id) else {
                continue;
            };
            let at = *place.entry(id.to_string()).or_insert_with(|| {
                let mut call = std::mem::take(&mut next);
                call.id = id.to_string();
                call.read_only = true;
                call.only_own = true;
                out.calls.push(call);
                out.calls.len() - 1
            });
            let call = &mut out.calls[at];
            let now = line.timestamp.as_str().and_then(seconds).unwrap_or(0.0);
            if call.began == 0.0 {
                call.began = now;
            }
            call.ended = now;
            if let Some(model) = line.message["model"].as_str().filter(|model| !model.starts_with('<')) {
                out.model.clear();
                out.model.push_str(model);
            }
            call.cheap_reads = line.message["model"].as_str().is_some_and(reads_cheaply);
            let number = |key: &str| usage.get(key).and_then(Value::as_f64).unwrap_or(0.0);
            // A message is written once per block; the last usage is the final one.
            call.input = number("input_tokens");
            call.cache_write = number("cache_creation_input_tokens");
            call.cache_read = number("cache_read_input_tokens");
            call.output = number("output_tokens");
            call.cache_write_1h = usage
                .pointer("/cache_creation/ephemeral_1h_input_tokens")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            for block in blocks.and_then(Value::as_array).into_iter().flatten() {
                match block.get("type").and_then(Value::as_str) {
                    Some("tool_use") => {
                        let name = block.get("name").and_then(Value::as_str).unwrap_or("?");
                        let input = block.get("input").unwrap_or(&Value::Null);
                        if let Some(id) = block.get("id").and_then(Value::as_str) {
                            names.insert(id.to_string(), name.to_string());
                            if matches!(name, "Agent" | "Task") {
                                out.launched.push(id.to_string());
                            }
                        }
                        out.handed_back |= name == "StructuredOutput"
                            && input["needs_full"].as_str().is_some_and(|why| !why.is_empty());
                        let reads = only_reads(name, input);
                        call.read_only &= reads;
                        let mine = uses_memorie(name, input);
                        // Reading code through Memorie stands in for reading it another way.
                        call.only_own &= mine && !name.ends_with("memory_gather");
                        if mine {
                            call.own_input += input.to_string().chars().count();
                            own.extend(block["id"].as_str().map(str::to_string));
                        }
                        if !mine && !given.is_empty() {
                            let input = input.to_string();
                            given.retain(|(file, size, at)| {
                                let is_used = input.contains(file.as_str());
                                // Opened again, it saved nothing.
                                if is_used && !reads {
                                    stood_in.push((*at, *size));
                                }
                                !is_used
                            });
                        }
                        call.tools
                            .push((name.to_string(), input.to_string().chars().count()));
                    }
                    Some("text") => {
                        call.text_chars += chars(block);
                        out.handed_back |= block["text"]
                            .as_str()
                            .is_some_and(|text| text.lines().any(|line| line.trim_start().starts_with(HANDED_BACK)));
                    }
                    _ => {}
                }
            }
        } else if line.kind == "user" {
            if line.summary == true {
                next.compacted = true;
                out.summaries.push(blocks.map_or(0, chars));
                continue;
            }
            match blocks {
                Some(Value::Array(blocks)) => {
                    for block in blocks {
                        if block.get("type").and_then(Value::as_str) == Some("tool_result") {
                            let id = block.get("tool_use_id").and_then(Value::as_str).unwrap_or_default();
                            let name = names.get(id).map_or("?", String::as_str);
                            let size = block.get("content").map_or(0, chars);
                            if own.contains(id) {
                                next.own_chars += size;
                            } else if name == "Bash" {
                                next.shortened.extend(block.get("content").and_then(shown));
                            }
                            next.results.push((name.to_string(), size));
                        } else {
                            next.user_chars += chars(block);
                        }
                    }
                }
                Some(text) => next.user_chars += chars(text),
                None => {}
            }
        }
    }
    // A file the agent worked on without opening it would have been read all the same: its text is no extra.
    for (at, size) in stood_in {
        if let Some(call) = out.calls.get_mut(at) {
            call.own_chars = call.own_chars.saturating_sub(size);
        }
    }
    // Calls that never reached the model (local error messages) carry no usage.
    let mut calls: Vec<Call> = Vec::with_capacity(out.calls.len());
    let mut held = Call::default();
    for mut call in out.calls {
        call.results.splice(0..0, held.results.drain(..));
        call.user_chars += std::mem::take(&mut held.user_chars);
        call.own_chars += std::mem::take(&mut held.own_chars);
        call.shortened.append(&mut held.shortened);
        if std::mem::take(&mut held.compacted) && !call.compacted {
            (call.compacted, call.auto, call.compacted_at) = (true, held.auto, held.compacted_at);
        }
        call.attached |= std::mem::take(&mut held.attached);
        if call.context() > 0.0 {
            call.read_only &= !call.tools.is_empty();
            call.only_own &= !call.tools.is_empty();
            calls.push(call);
        } else {
            held = call;
        }
    }
    out.calls = calls;
    (out, bad)
}

/// Prices of platform.claude.com/docs/en/about-claude/pricing, December 2026.
fn reads_cheaply(model: &str) -> bool {
    ["opus-5-5", "opus-5-6", "sonnet-5-5", "sonnet-5-6"].iter().any(|name| model.contains(name))
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// Characters of an output that Memorie shortened, up to its mark. Claude Code may add a line after it.
fn shown(content: &Value) -> Option<usize> {
    let text = match content {
        Value::String(text) => text.as_str(),
        _ => list(content).find_map(|block| block["text"].as_str())?,
    };
    let mark = text.rfind(SHORTENED)?;
    let (id, after) = text[mark + SHORTENED.len()..].split_once(']')?;
    // A file or a search that shows that mark was not shortened itself.
    let ends = !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit());
    (ends && after.trim().lines().count() <= 1).then(|| text[..text.len() - after.len()].chars().count())
}

/// Whether a tool call goes to Memorie: its tools, loading them, or its command line.
fn uses_memorie(name: &str, input: &Value) -> bool {
    const ASKS: [&str; 9] = ["show", "learn", "note", "notes", "search", "map", "guide", "errors", "gather"];
    name.starts_with(OWN_TOOLS)
        || name == "ToolSearch" && input["query"].as_str().is_some_and(|query| query.contains(OWN_TOOLS))
        || name == "Bash"
            && input["command"].as_str().is_some_and(|command| {
                let mut words = command.split_whitespace();
                words.next() == Some("memorie") && words.next().is_some_and(|word| ASKS.contains(&word))
            })
}

fn holds(value: &Value, text: &str) -> bool {
    value.as_str().is_some_and(|all| all.contains(text)) || list(value).any(|part| holds(part, text))
}

/// Characters of an attachment that come from Memorie.
fn own_chars(about: &Value) -> usize {
    let texts = |key: &str, own: fn(&str) -> bool| -> usize {
        list(&about[key])
            .filter_map(Value::as_str)
            .filter(|text| own(text))
            .map(|text| text.chars().count())
            .sum()
    };
    match about["type"].as_str() {
        Some("hook_additional_context") => {
            texts("content", |text| OWN_TEXTS.iter().any(|own| text.trim_start().starts_with(own)) || text.contains(CARRIED))
        }
        Some("mcp_instructions_delta") => texts("addedBlocks", |text| text.starts_with("## memorie\n")),
        Some("deferred_tools_delta") => texts("addedLines", |text| text.contains(OWN_TOOLS)),
        Some("skill_listing") => about["content"]
            .as_str()
            .into_iter()
            .flat_map(str::lines)
            .filter(|line| line.starts_with("- memorie"))
            .map(|line| line.chars().count())
            .sum(),
        _ => 0,
    }
}

/// The files in what a new chat got from Memorie, with their characters.
fn files_given(about: &Value) -> impl Iterator<Item = (String, usize)> {
    let is_hook = about["type"] == "hook_additional_context";
    let texts = list(&about["content"]).filter_map(Value::as_str).filter(move |text| is_hook && text.contains(CARRIED));
    texts.flat_map(|text| text.split("\n== ").skip(1)).filter_map(|part| {
        let (head, body) = part.split_once('\n')?;
        Some((head.strip_suffix(GIVEN)?.to_owned(), body.chars().count()))
    })
}

/// Seconds since 1970 of a UTC time such as 2030-01-31T10:20:30.123Z.
pub fn seconds(time: &str) -> Option<f64> {
    let part = |from: usize, to: usize| time.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (part(0, 4)?, part(5, 7)?, part(8, 10)?);
    // Days of the civil calendar, counting years from March.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = year * 365 + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400)
        + (month * 153 + 2) / 5
        + day
        - 719_469;
    Some((days * 86_400 + part(11, 13)? * 3_600 + part(14, 16)? * 60 + part(17, 19)?) as f64)
}

/// Characters of text in a string, a block or a list of blocks.
fn chars(value: &Value) -> usize {
    match value {
        Value::String(text) => text.chars().count(),
        Value::Array(items) => items.iter().map(chars).sum(),
        Value::Object(block) => match block.get("type").and_then(Value::as_str) {
            Some("image") => IMAGE_CHARS,
            _ => block
                .get("text")
                .or_else(|| block.get("content"))
                .map_or(0, chars),
        },
        _ => 0,
    }
}

/// Whether a tool call only looks at things. Unknown tools count as writing.
pub fn only_reads(name: &str, input: &Value) -> bool {
    match name {
        "Read" | "Grep" | "Glob" | "LS" | "WebFetch" | "WebSearch" | "ToolSearch" => true,
        "Bash" => input
            .get("command")
            .and_then(Value::as_str)
            .is_some_and(command_reads),
        _ => ["memory_map", "memory_search", "memory_open"]
            .iter()
            .any(|tool| name.ends_with(tool)),
    }
}

fn command_reads(command: &str) -> bool {
    // Redirections write files, except the usual ones that drop or join output.
    let plain = command
        .replace("2>/dev/null", "")
        .replace(">/dev/null", "")
        .replace("2>&1", "");
    if plain.contains('>') || plain.contains("$(") || plain.contains('`') {
        return false;
    }
    plain
        .split(['|', ';', '&', '\n'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .all(|part| {
            let mut words = part.split_whitespace();
            match words.next().unwrap_or("") {
                "ls" | "cat" | "head" | "tail" | "grep" | "rg" | "wc" | "sort" | "uniq" | "cut"
                | "tr" | "pwd" | "cd" | "echo" | "file" | "stat" | "du" | "tree" | "jq"
                | "which" | "date" | "diff" => true,
                "sed" => !part.contains(" -i"),
                "find" => !part.contains("-delete") && !part.contains("-exec"),
                "git" => matches!(
                    words.next(),
                    Some("status" | "log" | "diff" | "show" | "blame" | "grep" | "ls-files")
                ),
                _ => false,
            }
        })
}
