//! The subagents Memorie adds to Claude Code. `general-purpose` replaces the built-in one, which loads
//! every tool and connector before its first word. The built-in `claude` type still has them all, and
//! the short ones ask for it when a step needs it.

use crate::connect::{read, read_json, remove, write};
use anyhow::{Context, Result};
use prefix::{Carried, Server};
use serde_json::{Map, Value, json};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

pub(crate) const SHORT: &str = "general-purpose";
/// The main session with fewer servers. Its text is empty, so Claude Code keeps its own instructions.
pub(crate) const MAIN: &str = "memorie-lean";
/// Tells the main session where the servers it leaves out are.
pub(crate) const FULL: &str = "memorie-full";
/// The parts of the short one's text that its servers change.
const OWN_TOOLS: &str = "mcp__memorie__*";
const OTHERS: &str = "a browser, connectors, other MCP servers";
const SEARCH: &str = "WebSearch, ";
const NO_SKILLS: &str = "For a skill, a";
/// Folders inside `agents` are read too. This only stops links that go in circles.
const DEEPEST: usize = 8;

/// The exact text Memorie wrote in each file. A file that differs from it belongs to the person.
fn mark() -> Result<PathBuf> {
    Ok(store::data_dir()?.join("agents.json"))
}

fn is_ours(path: &Path, mark: &Value) -> Result<bool> {
    let known = path.to_str().and_then(|path| mark.get(path)).and_then(Value::as_str);
    Ok(known.is_some() && read(path)?.as_deref() == known)
}

/// Claude Code knows an agent by the `name` in its first lines, not by its file.
fn name(text: &str) -> Option<&str> {
    let head = text.trim_start_matches('\u{feff}').strip_prefix("---")?;
    let line = head.lines().skip(1).take_while(|line| line.trim_end() != "---").find_map(|line| line.strip_prefix("name:"))?;
    Some(line.split(" #").next()?.trim().trim_matches(['"', '\'']))
}

/// The names of the person's own agents.
fn theirs(folder: &Path, mark: &Value, depth: usize, names: &mut HashSet<String>) -> Result<()> {
    let Ok(entries) = fs::read_dir(folder) else { return Ok(()) };
    for path in entries.filter_map(|entry| Some(entry.ok()?.path())) {
        if path.is_dir() {
            if depth < DEEPEST {
                theirs(&path, mark, depth + 1, names)?;
            }
        } else if path.extension().is_some_and(|end| end == "md") && !is_ours(&path, mark)? {
            // One that is not text is not an agent either.
            let bytes = fs::read(&path).unwrap_or_default();
            names.extend(name(&String::from_utf8_lossy(&bytes)).map(str::to_owned));
        }
    }
    Ok(())
}

/// The built-in type with every tool.
pub(crate) const WHOLE: &str = "claude";

/// Whether the short type is Memorie's, here and in the project, which may have one of its own. The type
/// with every tool must be the built-in one too: one of the person's with its name is something else.
pub(crate) fn has_short(folder: &Path, project: Option<&Path>) -> Result<bool> {
    let mut names = HashSet::new();
    theirs(folder, &read_json(&mark()?)?, 0, &mut names)?;
    // The project's path may come without the links that the home folder's has.
    let real = |dir: &Path| fs::canonicalize(dir).ok();
    for dir in project.into_iter().flat_map(Path::ancestors).map(|dir| dir.join(".claude/agents")) {
        if real(&dir) != real(folder) {
            theirs(&dir, &Value::Null, 0, &mut names)?;
        }
    }
    Ok(!names.contains(SHORT) && !names.contains(WHOLE) && active(folder)?.iter().any(|name| name == SHORT))
}

/// A type Memorie wrote and the person deleted: they do not want it.
pub(crate) fn deleted(folder: &Path) -> Result<Vec<String>> {
    let known = read_json(&mark()?)?;
    let gone = known.as_object().into_iter().flatten().filter(|(path, _)| {
        Path::new(path).starts_with(folder) && fs::symlink_metadata(path).is_err()
    });
    Ok(gone.filter_map(|(_, text)| text.as_str().and_then(name).map(str::to_owned)).collect())
}

/// What `add` did. `main` is the agent for the main session, when it was asked for and could be written.
#[derive(Default)]
pub(crate) struct Added {
    pub main: bool,
    pub notes: Vec<String>,
}

/// Writes the subagents in `folder`, and the one for the main session without the tools of `servers`.
/// The short one gets the tools of `carried`. Those in `unwanted` are left out.
pub(crate) fn add(folder: &Path, servers: &[Server], carried: &Carried, unwanted: &[String]) -> Result<Added> {
    let mut known = read_json(&mark()?)?;
    let mut taken = HashSet::new();
    theirs(folder, &known, 0, &mut taken)?;
    let mut added = Added::default();

    let mut wanted = vec![(SHORT, short_text(carried))];
    // One is no use without the other.
    if !servers.is_empty() {
        if [FULL, MAIN].iter().any(|name| taken.contains(*name)) {
            added.notes.push(format!("You have your own agent '{FULL}' or '{MAIN}', so the main session was not changed."));
        } else {
            wanted.push((FULL, full_text(servers)));
            wanted.push((MAIN, main_text(servers)));
        }
    }
    wanted.retain(|(name, _)| !unwanted.iter().any(|unwanted| unwanted == name));
    let mut ready = Vec::new();
    for (name, text) in wanted {
        if taken.contains(name) {
            added.notes.push(format!("You have your own agent '{name}', so Memorie's was not added."));
            continue;
        }
        let path = folder.join(format!("{name}.md"));
        // A link that leads nowhere now is theirs too.
        let is_link = fs::symlink_metadata(&path).is_ok_and(|found| found.is_symlink());
        if (is_link || read(&path)?.is_some()) && !is_ours(&path, &known)? {
            added.notes.push(format!("You have your own {}, so it was not changed.", path.display()));
            continue;
        }
        known[path.to_str().context("the path is not valid text")?] = text.clone().into();
        added.main |= name == MAIN;
        ready.push((path, text));
    }
    // Those of an earlier install that are not wanted now.
    let old: Vec<_> = known.as_object().into_iter().flatten().map(|(path, _)| PathBuf::from(path)).collect();
    for path in old.iter().filter(|path| path.starts_with(folder) && !ready.iter().any(|(kept, _)| kept == *path)) {
        if is_ours(path, &known)? {
            fs::remove_file(path)?;
        }
        if let (Some(all), Some(path)) = (known.as_object_mut(), path.to_str()) {
            all.shift_remove(path);
        }
    }
    if known != json!({}) {
        write(&mark()?, &format!("{known:#}\n"))?;
    }
    for (path, text) in ready {
        write(&path, &text)?;
    }
    Ok(added)
}

/// The short subagent with what this person's subagents use. The tools of a server load on demand.
fn short_text(carried: &Carried) -> String {
    let mut text = include_str!("../../../agents/general-purpose.md").to_owned();
    if !carried.servers.is_empty() {
        let tools: String = carried.servers.iter().map(|server| format!(", mcp__{}__*", server.key)).collect();
        let names: Vec<_> = carried.servers.iter().map(|server| server.about.as_str()).filter(|name| !name.is_empty()).collect();
        text = text
            .replacen(OWN_TOOLS, &format!("{OWN_TOOLS}{tools}"), 1)
            .replacen(OTHERS, &format!("a browser, connectors or MCP servers other than {}", names.join(", ")), 1);
    }
    if carried.skills {
        text = text.replacen(SEARCH, &format!("{SEARCH}Skill, "), 1).replacen(NO_SKILLS, "For a", 1);
        // The paragraph that says how to do without them.
        if let Some(from) = text.find("Skills exist here")
            && let Some(size) = text[from..].find("\n\n")
        {
            text.replace_range(from..from + size + 2, "");
        }
    }
    text
}

/// The `tools` line of the short type that Memorie wrote.
pub(crate) fn short_tools(folder: &Path) -> Result<String> {
    let text = read(&folder.join(format!("{SHORT}.md")))?.unwrap_or_default();
    Ok(text.lines().find_map(|line| line.strip_prefix("tools: ")).unwrap_or_default().to_owned())
}

/// It names what to leave out, so tools that an app adds on its own always stay.
fn main_text(servers: &[Server]) -> String {
    let tools: Vec<_> = servers.iter().map(|server| format!("mcp__{}", server.key)).collect();
    format!("---\nname: {MAIN}\ndescription: Only for the main session.\ndisallowedTools: {}\n---\n", tools.join(", "))
}

/// Its description is all the main session knows of what it lacks.
fn full_text(servers: &[Server]) -> String {
    let names: Vec<_> = servers.iter().map(|server| server.about.as_str()).filter(|name| !name.is_empty()).collect();
    include_str!("../../../agents/memorie-full.md").replacen("{servers}", &names.join(", "), 1)
}

/// The names of the agents Memorie wrote that are still as it wrote them.
pub(crate) fn active(folder: &Path) -> Result<Vec<String>> {
    let known = read_json(&mark()?)?;
    let mut names = Vec::new();
    for (path, text) in known.as_object().into_iter().flatten() {
        if Path::new(path).starts_with(folder) && is_ours(Path::new(path), &known)? {
            names.extend(text.as_str().and_then(name).map(str::to_owned));
        }
    }
    Ok(names)
}

/// Removes the ones Memorie wrote in `folder` and nobody changed.
pub(crate) fn take_out(home: &Path, folder: &Path) -> Result<()> {
    let known = read_json(&mark()?)?;
    let (here, others): (Map<_, _>, Map<_, _>) = known
        .as_object()
        .into_iter()
        .flatten()
        .map(|(path, text)| (path.clone(), text.clone()))
        .partition(|(path, _)| Path::new(path).starts_with(folder));
    for path in here.keys().map(Path::new) {
        if is_ours(path, &known)? {
            remove(home, path)?;
        }
    }
    match (here.is_empty(), others.is_empty()) {
        (true, _) => Ok(()),
        (_, true) => Ok(fs::remove_file(mark()?)?),
        _ => write(&mark()?, &format!("{:#}\n", Value::from(others))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_is_known_by_its_name() {
        assert_eq!(name("---\nname: \"full\" # mine\ndescription: x\n---\nname: other\n"), Some("full"));
        assert_eq!(name("---\r\ndescription: x\r\nname: full\r\n---\r\n"), Some("full"));
        assert_eq!(name("---\ndescription: x\n---\nname: other\n"), None);
        assert_eq!(name("name: full\n"), None);
    }

    #[test]
    fn the_main_session_leaves_out_each_server_and_is_told_where_it_is() {
        let server = |key: &str, about: &str| Server { key: key.into(), about: about.into(), size: 1 };
        let plain = short_text(&Carried::default());
        assert!(!plain.contains("Skill,") && plain.contains("read its SKILL.md") && plain.contains("For a skill, a browser"), "{plain}");
        let short = short_text(&Carried { servers: vec![server("a-b", "a b")], skills: true });
        assert!(short.contains("WebSearch, Skill, ToolSearch") && short.contains("mcp__memorie__*, mcp__a-b__*\nmodel"), "{short}");
        assert!(short.contains("For a browser, connectors or MCP servers other than a b or starting") && !short.contains("SKILL.md"), "{short}");
        let servers = [server("claude_ai_Google_Drive", "Google Drive"), server("a-b", "a-b")];
        let main = main_text(&servers);
        assert!(main.contains("disallowedTools: mcp__claude_ai_Google_Drive, mcp__a-b\n"), "{main}");
        let full = full_text(&servers);
        assert!(full.contains("Google Drive, a-b") && !full.contains('{'), "{full}");
    }
}
