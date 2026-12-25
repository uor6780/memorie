//! Reads local transcripts: what each run carried before its first reply, and what it really used.
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// One transcript: a session, or a subagent of one.
#[derive(Default)]
pub struct Run {
    pub main: bool,
    /// Characters each source put in the fixed prefix.
    pub sources: BTreeMap<String, usize>,
    /// Skill name to the characters of its listing entry, and whether the entry was cut short.
    pub skills: BTreeMap<String, (usize, bool)>,
    /// Characters of the whole first request, when the transcript recorded it.
    pub request: Option<usize>,
    pub model: String,
    /// Real input tokens of the first call.
    pub first_input: u64,
    /// Model calls not already counted in another transcript.
    pub calls: u64,
    pub has_listing: bool,
    /// The app that ran it.
    pub host: String,
    /// Characters of the prefix by kind of content.
    pub kinds: BTreeMap<&'static str, usize>,
    pub compactions: u64,
    /// Characters of listings sent again after the first call.
    pub again: usize,
}

#[derive(Default)]
pub struct Scan {
    /// Newest first.
    pub runs: Vec<Run>,
    /// "skill:x", "agent:x", "mcp:x" or "tool:x" to the sessions that used it.
    pub used: BTreeMap<String, BTreeSet<String>>,
    /// Readable names of servers the app calls by an id.
    pub titles: BTreeMap<String, String>,
    pub sessions: usize,
    pub unreadable: usize,
}

/// How Claude Code spells a server name inside a tool name.
pub fn server_key(name: &str) -> String {
    let clean = |c: char| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' };
    name.chars().map(clean).collect()
}

/// The server part of `mcp__server__tool`.
pub fn tool_server(tool: &str) -> Option<&str> {
    let rest = tool.strip_prefix("mcp__")?;
    rest.split_once("__").map(|(server, _)| server)
}

pub fn chars(text: &str) -> usize {
    text.chars().count()
}

/// Characters of a value as sent, without counting JSON escapes as text.
fn weight(value: &Value) -> usize {
    match value {
        Value::String(s) => chars(s) + 2,
        Value::Array(a) => 2 + a.iter().map(|v| weight(v) + 1).sum::<usize>(),
        Value::Object(o) => 2 + o.iter().map(|(k, v)| k.len() + 4 + weight(v)).sum::<usize>(),
        other => other.to_string().len(),
    }
}

fn sessions(claude: &Path) -> Vec<(SystemTime, PathBuf)> {
    let mut found = Vec::new();
    for project in children(&claude.join("projects")) {
        for file in children(&project) {
            if file.extension().is_some_and(|e| e == "jsonl")
                && let Ok(time) = file.metadata().and_then(|m| m.modified())
            {
                found.push((time, file));
            }
        }
    }
    found.sort_by(|a, b| b.cmp(a));
    found
}

pub fn children(dir: &Path) -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> =
        std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    list.sort();
    list
}

pub fn nested(dir: &Path, out: &mut Vec<PathBuf>) {
    for path in children(dir) {
        if path.is_dir() {
            nested(&path, out);
        } else if path.extension().is_some_and(|e| e == "jsonl") {
            out.push(path);
        }
    }
}

/// Looks at the last `limit` sessions, no older than `days`, and their subagents.
pub fn scan(claude: &Path, limit: usize, days: Option<u64>) -> Scan {
    let mut out = Scan::default();
    let mut seen = HashSet::new();
    let oldest = days.and_then(|d| SystemTime::now().checked_sub(Duration::from_secs(d * 86_400)));
    for (time, file) in sessions(claude).into_iter().take(limit) {
        if oldest.is_some_and(|o| time < o) {
            break;
        }
        out.sessions += 1;
        let session = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        read(&file, true, &session, &mut seen, &mut out);
        let mut agents = Vec::new();
        nested(&file.with_extension(""), &mut agents);
        for agent in agents {
            read(&agent, false, &session, &mut seen, &mut out);
        }
    }
    out
}

fn read(
    path: &Path,
    main: bool,
    session: &str,
    seen: &mut HashSet<String>,
    out: &mut Scan,
) {
    let Ok(file) = File::open(path) else {
        out.unreadable += 1;
        return;
    };
    let mut reader = BufReader::with_capacity(1 << 20, file);
    let mut run = Run { main, ..Run::default() };
    let (mut shape, mut request) = (None::<Value>, None::<Value>);
    let mut blobs: BTreeMap<String, usize> = BTreeMap::new();
    let mut opened = false;
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => {
                out.unreadable += 1;
                break;
            }
        }
        let head = String::from_utf8_lossy(&line[..line.len().min(60)]).into_owned();
        // Request records are huge and only the first one describes the prefix.
        if opened && head.contains("\"type\":\"api-request") {
            continue;
        }
        let Ok(entry) = serde_json::from_slice::<Value>(&line) else { continue };
        match entry["type"].as_str().unwrap_or_default() {
            "api-request-shape" if shape.is_none() => {
                shape = match &entry["shape"] {
                    Value::String(s) => serde_json::from_str(s).ok(),
                    other => Some(other.clone()),
                };
            }
            "api-request-blob" => {
                let hash = entry["hash"].as_str().unwrap_or_default().to_owned();
                blobs.insert(hash, weight(&entry["message"]));
            }
            "api-request" if request.is_none() => request = Some(entry),
            "attachment" if !opened => attachment(&entry["attachment"], &mut run, out),
            "attachment" => {
                let mut later = Run::default();
                attachment(&entry["attachment"], &mut later, out);
                run.again += later.kinds.values().sum::<usize>();
            }
            "system" if entry["subtype"] == "compact_boundary" => run.compactions += 1,
            "user" => typed_commands(&entry["message"]["content"], session, out),
            "assistant" => {
                let message = &entry["message"];
                uses(&message["content"], session, out);
                let usage = &message["usage"];
                let input: u64 =
                    ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"]
                        .iter()
                        .filter_map(|k| usage[*k].as_u64())
                        .sum();
                let id = message["id"].as_str().unwrap_or_default();
                if input == 0 || id.is_empty() {
                    continue;
                }
                let fresh = seen.insert(id.to_owned());
                run.calls += u64::from(fresh);
                if !opened {
                    opened = true;
                    run.first_input = input;
                    run.host = entry["entrypoint"].as_str().unwrap_or("unknown").to_owned();
                    run.model = message["model"].as_str().unwrap_or_default().to_owned();
                    if let Some(shape) = &shape {
                        tools(shape, &mut run);
                        if fresh {
                            run.request = whole(shape, request.as_ref(), &blobs, &run.model);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if run.calls > 0 {
        out.runs.push(run);
    }
}

/// The first request in full, only if every message it sent was recorded.
fn whole(
    shape: &Value,
    request: Option<&Value>,
    blobs: &BTreeMap<String, usize>,
    model: &str,
) -> Option<usize> {
    let request = request?;
    if request["params"]["model"].as_str() != Some(model) || request["keep"].as_u64() != Some(0) {
        return None;
    }
    let mut total = weight(&shape["system"]);
    for tool in shape["tools"].as_array().into_iter().flatten() {
        if tool["defer_loading"].as_bool() != Some(true) {
            total += weight(tool);
        }
    }
    for hash in request["tail"].as_array()? {
        total += blobs.get(hash.as_str()?)?;
    }
    Some(total)
}

fn add(run: &mut Run, kind: &'static str, source: String, size: usize) {
    *run.kinds.entry(kind).or_default() += size;
    *run.sources.entry(source).or_default() += size;
}

fn tools(shape: &Value, run: &mut Run) {
    add(run, "system prompt", "system prompt".into(), weight(&shape["system"]));
    for tool in shape["tools"].as_array().into_iter().flatten() {
        if tool["defer_loading"].as_bool() == Some(true) {
            continue;
        }
        let name = tool["name"].as_str().unwrap_or_default();
        let (kind, source) = match tool_server(name) {
            Some(server) => ("MCP tool definitions", format!("mcp:{server}")),
            None => ("built-in tool definitions", format!("tool:{name}")),
        };
        add(run, kind, source, weight(tool));
    }
}

fn attachment(a: &Value, run: &mut Run, out: &mut Scan) {
    let strings = |key: &str| -> Vec<String> {
        let list = a[key].as_array().into_iter().flatten();
        list.filter_map(|v| v.as_str().map(str::to_owned)).collect()
    };
    match a["type"].as_str().unwrap_or_default() {
        "skill_listing" => {
            run.has_listing = true;
            let content = a["content"].as_str().unwrap_or_default();
            for (name, entry) in entries(content, &strings("names")) {
                let cut = entry.trim_end().ends_with('…');
                *run.kinds.entry("skill list").or_default() += chars(entry);
                run.skills.insert(name, (chars(entry), cut));
            }
        }
        "deferred_tools_delta" => {
            for (name, line) in strings("addedNames").iter().zip(strings("addedLines")) {
                let source = match tool_server(name) {
                    Some(server) => format!("mcp:{server}"),
                    None => "tool names loaded on demand".into(),
                };
                add(run, "names of tools loaded on demand", source, chars(&line) + 1);
            }
        }
        "agent_listing_delta" => {
            for (name, line) in strings("addedTypes").iter().zip(strings("addedLines")) {
                add(run, "agent types", format!("agent:{name}"), chars(&line) + 1);
            }
        }
        "mcp_instructions_delta" => {
            for (name, block) in strings("addedNames").iter().zip(strings("addedBlocks")) {
                add(run, "MCP server instructions", format!("note:{}", server_key(name)), chars(&block) + 2);
                if let Some((_, rest)) = block.split_once("This connector is named \"")
                    && let Some((title, _)) = rest.split_once('"')
                {
                    out.titles.insert(server_key(name), title.to_owned());
                }
            }
        }
        "instructions" => {
            for file in a["files"].as_array().into_iter().flatten() {
                let path = file["path"].as_str().unwrap_or("unknown");
                add(run, "instruction files", format!("file:{path}"), weight(&file["content"]));
            }
        }
        "hook_additional_context" if a["hookEvent"] == "SessionStart" => {
            add(run, "session start hooks", "session start hooks".into(), weight(&a["content"]));
        }
        _ => {}
    }
}

/// Splits the listing into one entry per known name; descriptions may span lines.
fn entries<'a>(content: &'a str, names: &[String]) -> Vec<(String, &'a str)> {
    let mut starts: Vec<(usize, &String)> = Vec::new();
    for name in names {
        let mark = format!("- {name}");
        let hit = content.match_indices(&mark).find(|(at, _)| {
            let next = content[at + mark.len()..].chars().next();
            (*at == 0 || content.as_bytes()[at - 1] == b'\n')
                && matches!(next, None | Some(':' | '\n' | ' '))
        });
        if let Some((at, _)) = hit {
            starts.push((at, name));
        }
    }
    starts.sort();
    let ends = starts.iter().skip(1).map(|s| s.0).chain([content.len()]);
    starts.iter().zip(ends).map(|((at, name), end)| ((*name).clone(), &content[*at..end])).collect()
}

fn mark(out: &mut Scan, key: String, session: &str) {
    out.used.entry(key).or_default().insert(session.to_owned());
}

fn uses(content: &Value, session: &str, out: &mut Scan) {
    for block in content.as_array().into_iter().flatten() {
        if block["type"] != "tool_use" {
            continue;
        }
        let name = block["name"].as_str().unwrap_or_default();
        let input = &block["input"];
        mark(out, format!("tool:{name}"), session);
        if let Some(server) = tool_server(name) {
            mark(out, format!("mcp:{server}"), session);
        }
        if let Some(skill) = input["skill"].as_str() {
            mark(out, format!("skill:{}", skill.trim_start_matches('/')), session);
        }
        if matches!(name, "Agent" | "Task") {
            let kind = input["subagent_type"].as_str().unwrap_or("general-purpose");
            mark(out, format!("agent:{kind}"), session);
        }
        // Opening a skill's files by path is use too, without the Skill tool.
        for value in input.as_object().into_iter().flat_map(|o| o.values()) {
            for part in value.as_str().unwrap_or_default().split("skills/").skip(1) {
                let stop = |c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_');
                let skill = part.split(stop).next().unwrap_or_default();
                if !skill.is_empty() {
                    mark(out, format!("skill:{skill}"), session);
                }
            }
        }
    }
}

/// `/name` typed by the person.
fn typed_commands(content: &Value, session: &str, out: &mut Scan) {
    let mut texts: Vec<&str> = content.as_str().into_iter().collect();
    texts.extend(content.as_array().into_iter().flatten().filter_map(|b| b["text"].as_str()));
    for text in texts {
        for part in text.split("<command-name>").skip(1) {
            if let Some((name, _)) = part.split_once("</command-name>") {
                let name = name.trim().trim_start_matches('/');
                mark(out, format!("skill:{name}"), session);
            }
        }
    }
}
