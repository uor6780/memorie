//! Reads the setup on disk: plugins, skills, servers and instruction files. Never writes.
use crate::scan::{chars, children, server_key};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Longest description Claude Code lists for one skill.
const LISTED: usize = 1536;

pub struct Plugin {
    /// The key of `enabledPlugins`.
    pub id: String,
    /// The namespace of its skills and agents.
    pub name: String,
    pub enabled: bool,
    /// Parts that work without being called, so transcripts cannot show they are unused.
    pub silent: bool,
    pub skills: BTreeMap<String, usize>,
    pub agents: BTreeMap<String, usize>,
}

#[derive(Default)]
pub struct Setup {
    pub plugins: Vec<Plugin>,
    /// Personal skills, by name, with the characters of a full listing entry.
    pub skills: BTreeMap<String, usize>,
    pub project_skills: BTreeMap<String, usize>,
    /// Skills that came with the claude.ai account.
    pub account_skills: BTreeMap<String, usize>,
    /// Personal and claude.ai servers: tool-name spelling to configured name.
    pub servers: BTreeMap<String, BTreeSet<String>>,
    /// CLAUDE.md files and what they import.
    pub files: BTreeMap<PathBuf, usize>,
    /// Skills, plugins and servers Claude Code itself counted as used, at any time.
    pub counted: BTreeSet<String>,
    /// Names already decided by the person in skillOverrides.
    pub overridden: BTreeSet<String>,
    pub denied: BTreeSet<String>,
    pub deny_rules: BTreeSet<String>,
}

pub fn json(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// Name and full listing size of the skill in a SKILL.md or agent file.
fn described(path: &Path, prefix: &str) -> Option<(String, usize)> {
    let text = std::fs::read_to_string(path).ok()?;
    let front = text.strip_prefix("---")?.split("\n---").next()?;
    let field = |key: &str| -> Option<String> {
        let mut lines = front.lines().skip_while(|l| !l.starts_with(key));
        let first = lines.next()?[key.len()..].trim();
        let mut value = first.trim_start_matches(['>', '|', '-']).trim().to_owned();
        for more in lines.take_while(|l| l.starts_with(' ') || l.is_empty()) {
            value.push(' ');
            value.push_str(more.trim());
        }
        Some(value.trim().trim_matches(['"', '\'']).to_owned())
    };
    let folder = match path.file_name()?.to_str()? {
        "SKILL.md" => path.parent()?.file_name()?.to_str()?.to_owned(),
        _ => path.file_stem()?.to_str()?.to_owned(),
    };
    let name = format!("{prefix}{}", field("name:").unwrap_or(folder));
    let text = chars(&field("description:").unwrap_or_default());
    let extra = chars(&field("when_to_use:").unwrap_or_default());
    let size = chars(&name) + 5 + (text + extra).min(LISTED);
    Some((name, size))
}

fn skills_in(dir: &Path, prefix: &str) -> BTreeMap<String, usize> {
    children(dir).iter().filter_map(|d| described(&d.join("SKILL.md"), prefix)).collect()
}

fn plugin(dir: &Path, origin: &str, id: Option<&str>) -> Option<Plugin> {
    let manifest = json(&dir.join(".claude-plugin/plugin.json"));
    let name = manifest["name"].as_str()?.to_owned();
    let prefix = format!("{name}:");
    let agents = children(&dir.join("agents"));
    let silent = ["hooks", ".lsp.json", "output-styles", "monitors", "settings.json", "themes"]
        .iter()
        .any(|p| dir.join(p).exists())
        || ["hooks", "lspServers", "outputStyles", "monitors"]
            .iter()
            .any(|k| !manifest[*k].is_null());
    let mut skills = skills_in(&dir.join("skills"), &prefix);
    for file in children(&dir.join("commands")) {
        skills.extend(described(&file, &prefix));
    }
    Some(Plugin {
        id: id.map_or_else(|| format!("{name}@{origin}"), str::to_owned),
        enabled: true,
        silent,
        skills,
        agents: agents.iter().filter_map(|f| described(f, &prefix)).collect(),
        name,
    })
}

fn instructions(path: &Path, depth: usize, out: &mut BTreeMap<PathBuf, usize>, home: &Path) {
    let Ok(text) = std::fs::read_to_string(path) else { return };
    if out.insert(path.to_owned(), chars(&text)).is_some() || depth == 4 {
        return;
    }
    let mut fenced = false;
    for line in text.lines() {
        fenced ^= line.trim_start().starts_with("```");
        if fenced {
            continue;
        }
        for word in line.split_whitespace().filter_map(|w| w.strip_prefix('@')) {
            let target = match word.strip_prefix("~/") {
                Some(rest) => home.join(rest),
                None => path.parent().unwrap_or(Path::new("/")).join(word),
            };
            if target.is_file() {
                instructions(&target, depth + 1, out, home);
            }
        }
    }
}

/// `claude` is Claude Code's own folder. When it is not the usual one, its state file is inside.
pub fn read(home: &Path, claude: &Path, project: &Path) -> Setup {
    let mut out = Setup::default();
    // Later files win, as in Claude Code.
    let settings = [
        json(&claude.join("settings.json")),
        json(&project.join(".claude/settings.json")),
        json(&project.join(".claude/settings.local.json")),
    ];
    let mut enabled: BTreeMap<String, bool> = BTreeMap::new();
    for file in &settings {
        for (id, on) in file["enabledPlugins"].as_object().into_iter().flatten() {
            enabled.insert(id.clone(), on.as_bool().unwrap_or(true));
        }
        for name in file["skillOverrides"].as_object().into_iter().flat_map(|o| o.keys()) {
            out.overridden.insert(name.clone());
        }
        for entry in file["deniedMcpServers"].as_array().into_iter().flatten() {
            out.denied.extend(entry["serverName"].as_str().map(str::to_owned));
        }
        for rule in file["permissions"]["deny"].as_array().into_iter().flatten() {
            out.deny_rules.extend(rule.as_str().map(str::to_owned));
        }
    }

    let installed = json(&claude.join("plugins/installed_plugins.json"));
    for (id, copies) in installed["plugins"].as_object().into_iter().flatten() {
        let dir = copies[0]["installPath"].as_str().map(PathBuf::from);
        if let Some(mut found) = dir.and_then(|d| plugin(&d, "", Some(id))) {
            found.enabled = enabled.get(id) == Some(&true);
            out.plugins.push(found);
        }
    }
    for account in children(&claude.join("plugins/synced")) {
        for dir in children(&account) {
            let Some(mut found) = plugin(&dir, "synced", None) else { continue };
            found.enabled = enabled.get(&found.id) != Some(&false);
            // Older copies of a synced plugin can stay on disk beside the current one.
            match out.plugins.iter_mut().find(|p| p.id == found.id) {
                Some(known) => {
                    known.silent |= found.silent;
                    known.skills.extend(found.skills);
                    known.agents.extend(found.agents);
                }
                None => out.plugins.push(found),
            }
        }
    }

    out.skills = skills_in(&claude.join("skills"), "");
    out.project_skills = skills_in(&project.join(".claude/skills"), "");
    for account in children(&claude.join("skills/synced")) {
        for dir in [account.clone(), account.join("skills")] {
            out.account_skills.extend(skills_in(&dir, "anthropic-skills:"));
        }
    }

    let state = json(&if claude == home.join(".claude") { home } else { claude }.join(".claude.json"));
    let own = state["mcpServers"].as_object().into_iter().flat_map(|o| o.keys().cloned());
    let ever = state["claudeAiMcpEverConnected"].as_array().into_iter().flatten();
    let connectors = ever.filter_map(|v| v.as_str().map(str::to_owned));
    for name in own.chain(connectors) {
        out.servers.entry(server_key(&name)).or_default().insert(name);
    }
    for (key, kind) in [("skillUsage", "skill"), ("pluginUsage", "plugin")] {
        for (name, use_) in state[key].as_object().into_iter().flatten() {
            if use_["usageCount"].as_u64().unwrap_or(0) > 0 {
                out.counted.insert(format!("{kind}:{name}"));
            }
        }
    }

    instructions(&claude.join("CLAUDE.md"), 0, &mut out.files, home);
    for dir in project.ancestors() {
        for name in ["CLAUDE.md", ".claude/CLAUDE.md", "CLAUDE.local.md"] {
            instructions(&dir.join(name), 0, &mut out.files, home);
        }
    }
    out
}
