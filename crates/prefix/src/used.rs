//! Which MCP servers the person's main sessions load and never use, and which their subagents do use.
//! Every call pays for what it carries.
use crate::scan::{children, nested, server_key, tool_server};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, SystemTime},
};

/// Use is remembered this long. In 30 days of real chats a memory of 30 days would have hidden something
/// needed in 7 of 21 chats, and a longer one in none.
const DAYS: u64 = 90;
/// Without use in fewer chats, nothing is known about a server.
const ENOUGH: usize = 3;
/// Characters a server adds to a chat. Below, one hand-off costs more than hiding it ever saves.
const LEAST: usize = 1_000;
/// All of them together, for the same reason.
const LEAST_TOTAL: usize = 4_000;
/// Agents that have what the main session does not: what they use, the main session needed.
const WHOLE: [&str; 2] = ["memorie-full", "claude"];

/// Characters per token, roughly.
const PER_TOKEN: usize = 4;
/// Most that the servers of the short subagent add to its start, in characters: about 1,500 tokens.
const MOST_ADDED: usize = 1_500 * PER_TOKEN;
/// What a tool that is missing costs, in tokens: a second agent, which starts with everything.
const HAND_OFF: usize = 68_000;
/// What a token at the start costs until the agent ends: written once and read again by each of about 27 calls.
const CARRIED: usize = 4;
/// The types that the short subagent stands in for. A transcript without its type is from an old version.
const SHORT_FOR: [&str; 5] = ["general-purpose", "workflow-subagent", "claude", "memorie-full", ""];
/// The list of skills weighs about 3,500 tokens, so it is carried when more than one run in this many opens one.
const SKILL_RUNS: usize = 100;
/// The tool that opens a skill.
const SKILL: &str = "Skill";
/// The short subagent always has these.
const ALWAYS: [&str; 2] = ["memorie", "ccd_turn"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    /// As in the names of its tools: `mcp__<key>__`.
    pub key: String,
    /// What it is, in a few words.
    pub about: String,
    /// Characters it adds to the start of a chat.
    pub size: usize,
}

/// The characters of each tool in a chat. A compaction announces them all again, which is not more.
type Tools = BTreeMap<String, usize>;

#[derive(Default)]
struct Offer {
    chats: usize,
    /// In the newest chat that had it: apps change what they send.
    size: usize,
    newest: Option<SystemTime>,
    title: Option<String>,
    tools: BTreeSet<String>,
}

#[derive(Default)]
struct Seen {
    offers: BTreeMap<String, Offer>,
    used: BTreeSet<String>,
}

/// The person's main chats of the last days with the subagents of each. Temporary folders do not count.
fn chats(folder: &Path) -> Vec<(PathBuf, SystemTime, Vec<PathBuf>)> {
    let oldest = SystemTime::now().checked_sub(Duration::from_secs(DAYS * 86_400));
    let recent = |path: &Path| path.metadata().ok()?.modified().ok().filter(|time| oldest.is_none_or(|oldest| *time >= oldest));
    let mut found = Vec::new();
    for project in children(&folder.join("projects")) {
        if is_temporary(&project.file_name().unwrap_or_default().to_string_lossy()) {
            continue;
        }
        for chat in children(&project) {
            if chat.extension().is_none_or(|e| e != "jsonl") {
                continue;
            }
            let Some(time) = recent(&chat) else { continue };
            let mut agents = Vec::new();
            nested(&chat.with_extension("").join("subagents"), &mut agents);
            found.push((chat, time, agents));
        }
    }
    found
}

/// The servers to leave out of the main session, the biggest first. `folder` is Claude Code's own.
pub fn unused_servers(folder: &Path) -> Vec<Server> {
    let mut seen = Seen::default();
    for (chat, time, agents) in chats(folder) {
        seen.main(&chat, time);
        for agent in agents.iter().filter(|agent| WHOLE.contains(&kind(agent).as_str())) {
            seen.read(agent, None);
        }
    }
    let mut found: Vec<_> = seen
        .offers
        .into_iter()
        .filter(|(key, offer)| offer.chats >= ENOUGH && offer.size >= LEAST && key != "memorie" && !seen.used.contains(key))
        .map(|(key, offer)| Server { about: about(&key, &offer), key, size: offer.size })
        .collect();
    found.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.key.cmp(&b.key)));
    if found.iter().map(|server| server.size).sum::<usize>() < LEAST_TOTAL {
        found.clear();
    }
    found
}

/// What the short subagent should have besides its usual tools. With no history, nothing.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Carried {
    /// The most used first.
    pub servers: Vec<Server>,
    pub skills: bool,
}

/// What subagents of this person use so often that carrying it always costs less than starting a second agent
/// now and then.
pub fn agent_use(folder: &Path) -> Carried {
    let chats = chats(folder);
    let agents: Vec<_> = chats.iter().flat_map(|(_, _, agents)| agents).collect();
    let (mut total, mut uses) = (0, BTreeMap::<String, usize>::new());
    for used in in_parallel(&agents, |agent| {
        SHORT_FOR.contains(&kind(agent).as_str()).then(|| {
            let mut seen = Seen::default();
            seen.read(agent, None);
            seen.used
        })
    }) {
        let Some(used) = used else { continue };
        total += 1;
        for key in used {
            *uses.entry(key).or_default() += 1;
        }
    }
    let skills = uses.remove(SKILL).unwrap_or_default() * SKILL_RUNS > total;
    uses.retain(|key, _| !ALWAYS.contains(&key.as_str()) && server_key(key) == *key);
    if uses.is_empty() {
        return Carried { servers: Vec::new(), skills };
    }
    // Only a main chat's record tells how much each server weighs: names on demand, or whole definitions.
    let mut seen = Seen::default();
    for (chat, time, _) in &chats {
        seen.main(chat, *time);
    }
    let mut found: Vec<_> = uses
        .into_iter()
        .filter_map(|(key, times)| {
            let offer = seen.offers.get(&key).filter(|offer| offer.size > 0)?;
            let pays = times * HAND_OFF * PER_TOKEN >= offer.size * CARRIED * total;
            pays.then(|| (times, Server { about: about(&key, offer), size: offer.size, key }))
        })
        .collect();
    found.sort_by(|(a, one), (b, other)| b.cmp(a).then_with(|| one.size.cmp(&other.size)).then_with(|| one.key.cmp(&other.key)));
    let mut left = MOST_ADDED;
    found.retain(|(_, server)| {
        let fits = server.size <= left;
        left -= if fits { server.size } else { 0 };
        fits
    });
    Carried { servers: found.into_iter().map(|(_, server)| server).collect(), skills }
}

/// There may be thousands of them, some very long.
fn in_parallel<T: Send>(files: &[&PathBuf], work: impl Fn(&Path) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(2, usize::from).min(6);
    std::thread::scope(|scope| {
        let run = || {
            let mut done = Vec::new();
            while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                done.push(work(file));
            }
            done
        };
        let running: Vec<_> = (0..threads).map(|_| scope.spawn(run)).collect();
        running.into_iter().flat_map(|thread| thread.join().unwrap_or_default()).collect()
    })
}

/// The type of a subagent, or nothing when its record does not say.
fn kind(transcript: &Path) -> String {
    crate::setup::json(&transcript.with_extension("meta.json"))["agentType"].as_str().unwrap_or_default().to_owned()
}

/// Claude Code names a project's folder by its path, with `-` for every other character.
fn is_temporary(folder: &str) -> bool {
    let own = std::env::temp_dir().to_string_lossy().replace(|c: char| !c.is_ascii_alphanumeric(), "-");
    let own = own.trim_end_matches('-');
    ["-tmp", "-private-tmp", "-var-tmp", "-private-var-tmp", "-var-folders", "-private-var-folders", own]
        .iter()
        .filter_map(|start| folder.strip_prefix(start))
        .any(|rest| rest.is_empty() || rest.starts_with('-'))
}

impl Seen {
    fn main(&mut self, chat: &Path, time: SystemTime) {
        let mut offered = Tools::new();
        self.read(chat, Some(&mut offered));
        let mut sizes: BTreeMap<&str, usize> = BTreeMap::new();
        for (tool, size) in &offered {
            *sizes.entry(tool_server(tool).unwrap_or_default()).or_default() += size;
        }
        for (key, size) in sizes {
            let offer = self.offers.entry(key.to_owned()).or_default();
            offer.chats += 1;
            if offer.newest < Some(time) {
                (offer.newest, offer.size) = (Some(time), size);
            }
        }
    }

    /// Transcripts are large: only the lines that can say something are understood.
    fn read(&mut self, path: &Path, mut offered: Option<&mut Tools>) {
        let Ok(file) = File::open(path) else { return };
        let mut reader = BufReader::with_capacity(1 << 20, file);
        let mut has_shape = false;
        let mut line = Vec::new();
        while { line.clear(); reader.read_until(b'\n', &mut line).is_ok_and(|size| size > 0) } {
            let text = String::from_utf8_lossy(&line);
            let is_shape = text.get(..60.min(text.len())).is_some_and(|head| head.contains("\"type\":\"api-request-shape"));
            if is_shape && (has_shape || offered.is_none()) {
                continue;
            }
            let is_offer = text.contains("\"type\":\"deferred_tools_delta\"") || text.contains("\"type\":\"mcp_instructions_delta\"");
            if !(is_shape || is_offer || text.contains("\"name\":\"mcp__") || text.contains("\"name\":\"Skill\"")) {
                continue;
            }
            let Ok(entry) = serde_json::from_str::<Value>(&text) else { continue };
            match entry["type"].as_str() {
                Some("assistant") => {
                    let blocks = entry["message"]["content"].as_array().into_iter().flatten();
                    let names = blocks.filter(|block| block["type"] == "tool_use").filter_map(|block| block["name"].as_str());
                    self.used.extend(names.filter_map(|name| if name == SKILL { Some(name) } else { tool_server(name) }).map(str::to_owned));
                }
                Some("api-request-shape") => {
                    has_shape = true;
                    let shape = match &entry["shape"] {
                        Value::String(text) => serde_json::from_str(text).unwrap_or_default(),
                        other => other.clone(),
                    };
                    for tool in shape["tools"].as_array().into_iter().flatten().filter(|tool| tool["defer_loading"] != true) {
                        self.tool(tool["name"].as_str().unwrap_or_default(), tool.to_string().len(), &mut offered);
                    }
                }
                Some("attachment") => self.offer(&entry["attachment"], &mut offered),
                _ => {}
            }
        }
    }

    fn tool(&mut self, name: &str, size: usize, offered: &mut Option<&mut Tools>) {
        let (Some(server), Some(offered)) = (tool_server(name), offered) else { return };
        let known = offered.entry(name.to_owned()).or_default();
        *known = size.max(*known);
        let tool = name.rsplit("__").next().unwrap_or_default().to_owned();
        self.offers.entry(server.to_owned()).or_default().tools.insert(tool);
    }

    fn offer(&mut self, a: &Value, offered: &mut Option<&mut Tools>) {
        let list = |key: &str| a[key].as_array().into_iter().flatten().map(|v| v.as_str().unwrap_or_default());
        match a["type"].as_str() {
            Some("deferred_tools_delta") => {
                for (name, line) in list("addedNames").zip(list("addedLines")) {
                    self.tool(name, line.len() + 1, offered);
                }
            }
            Some("mcp_instructions_delta") => {
                for (name, block) in list("addedNames").zip(list("addedBlocks")) {
                    // Its instructions stay in the main session without its tools, so they are no saving.
                    let key = server_key(name);
                    let title = block.split_once("This connector is named \"").and_then(|(_, rest)| rest.split_once('"'));
                    if let Some((title, _)) = title {
                        self.offers.entry(key).or_default().title = Some(title.to_owned());
                    }
                }
            }
            _ => {}
        }
    }
}

/// Its title or its name, or two of its tools when the app only gave it a number.
fn about(key: &str, offer: &Offer) -> String {
    let is_number = key.len() == 36 && key.matches('-').count() == 4;
    let words = match &offer.title {
        Some(title) => title.clone(),
        None if is_number => offer.tools.iter().take(2).cloned().collect::<Vec<_>>().join(" and "),
        None => {
            let name = key.strip_prefix("claude_ai_").unwrap_or(key);
            // A plugin's server repeats the plugin's name.
            name.strip_prefix("plugin_").and_then(|name| name.split_once('_')).map_or(name, |(_, name)| name).replace('_', " ")
        }
    };
    // It goes in a file that the agent reads, and it comes from the server.
    let is_plain = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.');
    words.chars().filter(|c| is_plain(*c)).take(40).collect::<String>().trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn write(home: &Path, path: &str, lines: &[Value]) {
        let path = home.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, lines.iter().map(|line| format!("{line}\n")).collect::<String>()).unwrap();
    }

    fn offer(servers: &[&str]) -> Value {
        let names: Vec<_> = servers.iter().map(|server| format!("mcp__{server}__list")).collect();
        let lines: Vec<_> = names.iter().map(|name| format!("{name}{}", " words".repeat(900))).collect();
        json!({"type": "attachment", "attachment": {"type": "deferred_tools_delta", "addedNames": names, "addedLines": lines}})
    }

    fn call(tool: &str) -> Value {
        json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": tool, "input": {}}]}})
    }

    fn keys(home: &Path) -> Vec<String> {
        unused_servers(home).into_iter().map(|server| server.key).collect()
    }

    #[test]
    fn only_what_no_main_session_used_is_left_out() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let all = ["maps", "mail", "claude_ai_Big_Files", "memorie"];
        for chat in 0..3 {
            assert!(keys(home).is_empty(), "too few chats to know");
            write(home, &format!("projects/-work/{chat}.jsonl"), &[offer(&all)]);
        }
        assert_eq!(keys(home), ["claude_ai_Big_Files", "mail", "maps"]);
        assert_eq!(unused_servers(home)[0].about, "Big Files");

        write(home, "projects/-work/1.jsonl", &[offer(&all), call("mcp__mail__list")]);
        // Text that only speaks of a tool is not use, nor is a temporary project or an ordinary subagent.
        let said = json!({"type": "user", "message": {"content": "{\"name\":\"mcp__maps__list\"}"}});
        write(home, "projects/-work/2.jsonl", &[offer(&all), said]);
        write(home, "projects/-tmp-x/9.jsonl", &[call("mcp__maps__list")]);
        write(home, "projects/-work/2/subagents/agent-a.jsonl", &[call("mcp__maps__list")]);
        write(home, "projects/-work/2/subagents/agent-a.meta.json", &[json!({"agentType": "Explore"})]);
        assert_eq!(keys(home), ["claude_ai_Big_Files", "maps"]);

        // Used through the agent that has everything: it comes back.
        write(home, "projects/-work/2/subagents/agent-a.meta.json", &[json!({"agentType": "memorie-full"})]);
        assert_eq!(keys(home), ["claude_ai_Big_Files"]);
    }

    #[test]
    fn subagents_get_what_they_use_often() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let few = |servers: &[(&str, usize)]| {
            let names: Vec<_> = servers.iter().map(|(server, _)| format!("mcp__{server}__list")).collect();
            let lines: Vec<_> = servers.iter().map(|(_, size)| "x".repeat(*size)).collect();
            json!({"type": "attachment", "attachment": {"type": "deferred_tools_delta", "addedNames": names, "addedLines": lines}})
        };
        let agent = |id: usize, kind: &str, tools: &[&str]| {
            let calls: Vec<_> = tools.iter().map(|tool| call(tool)).collect();
            write(home, &format!("projects/-work/1/subagents/workflows/w/agent-{id}.jsonl"), &calls);
            write(home, &format!("projects/-work/1/subagents/workflows/w/agent-{id}.meta.json"), &[json!({"agentType": kind})]);
        };
        let keys = || agent_use(home).servers.into_iter().map(|server| server.key).collect::<Vec<_>>();
        assert!(keys().is_empty(), "no history");
        write(home, "projects/-work/1.jsonl", &[few(&[("often", 2_000), ("once", 1_000), ("heavy", 9_000), ("second", 2_600), ("third", 2_100), ("other", 40)])]);
        for id in 0..100 {
            agent(id, "general-purpose", &["mcp__memorie__memory_map"]);
        }
        assert!(keys().is_empty(), "it always has that one");
        for id in 0..20 {
            agent(id, "general-purpose", &["mcp__often__list", "mcp__heavy__list"]);
        }
        agent(20, "workflow-subagent", &["mcp__second__list", "mcp__third__list", "mcp__once__list"]);
        agent(21, "claude", &["mcp__second__list", "mcp__third__list", "mcp__unknown__list"]);
        agent(22, "workflow-subagent", &["mcp__second__list", "mcp__second__list", "mcp__third__list"]);
        agent(23, "general-purpose", &["mcp__second__list", "mcp__third__list"]);
        agent(24, "general-purpose", &["mcp__second__list"]);
        agent(25, "Explore", &["mcp__other__list"]);
        // `heavy` alone passes the limit, `third` does not fit after the more used, `once` does not pay.
        assert_eq!(keys(), ["often", "second"]);

        agent(100, "general-purpose", &["Skill"]);
        assert!(!agent_use(home).skills, "one run in 100 is not enough");
        agent(101, "general-purpose", &["Skill"]);
        assert!(agent_use(home).skills);
    }

    #[test]
    fn small_servers_stay_and_words_from_a_server_are_plain() {
        let home = tempfile::tempdir().unwrap();
        let small = json!({"type": "attachment", "attachment": {"type": "deferred_tools_delta", "addedNames": ["mcp__s__a"], "addedLines": ["mcp__s__a"]}});
        for chat in 0..4 {
            write(home.path(), &format!("projects/-work/{chat}.jsonl"), std::slice::from_ref(&small));
        }
        assert!(keys(home.path()).is_empty());
        let named = |title: Option<&str>| Offer { title: title.map(str::to_owned), tools: ["b".into(), "a".into()].into(), ..Offer::default() };
        let number = "0f098b27-85b2-428a-8518-7628ead903b3";
        assert_eq!(about(number, &named(None)), "a and b");
        assert_eq!(about(number, &named(Some("Mail\n---\nname: x"))), "Mail---name x");
        assert_eq!(about("plugin_big-files_files", &named(None)), "files");
    }
}
