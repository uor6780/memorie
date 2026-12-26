//! Installs Memorie for the whole account: the MCP server, the skills and the hooks.
//! Paths come from each product's documentation; the sources are in `docs/agents.md`.

use crate::{
    Agent,
    clients::{Shape, known_names, program, shape},
    connect::{self as hooks, add_codex_server, is_program, read, read_json, remove, write},
    jsonc, repair,
    savings::{self, Savings},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// What `install` left working. `notes` is what the person should know.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Installed {
    pub mcp: bool,
    pub skills: bool,
    pub hooks: bool,
    pub notes: Vec<String>,
}

const NAME: &str = "memorie";
const FOREIGN: &str = "Claude Code already has another server named 'memorie'; rename it and try again";
pub(crate) const SKILLS: [(&str, &str); 3] = [
    ("memorie", include_str!("../../../skills/memorie/SKILL.md")),
    ("memorie-map", include_str!("../../../skills/memorie-map/SKILL.md")),
    ("memorie-share", include_str!("../../../skills/memorie-share/SKILL.md")),
];

fn home() -> Result<PathBuf> {
    env::home_dir().context("no home folder found")
}

/// A folder the agent lets the person move with a variable.
fn base(variable: &str, usual: &str) -> Result<PathBuf> {
    match env::var_os(variable).filter(|dir| !dir.is_empty()) {
        Some(dir) => Ok(PathBuf::from(dir)),
        None => Ok(home()?.join(usual)),
    }
}

fn claude_folder() -> Result<PathBuf> {
    base("CLAUDE_CONFIG_DIR", ".claude")
}

/// The file Claude Code writes for itself; Memorie only reads it.
fn claude_state() -> Result<PathBuf> {
    match env::var_os("CLAUDE_CONFIG_DIR").filter(|dir| !dir.is_empty()) {
        Some(dir) => Ok(PathBuf::from(dir).join(".claude.json")),
        None => Ok(home()?.join(".claude.json")),
    }
}

/// The account's MCP settings and the key that holds the servers.
pub(crate) fn server_file(id: &str) -> Result<Option<(PathBuf, &'static str)>> {
    let home = home()?;
    let pick = |folder: &str, names: [&str; 2]| {
        let folder = home.join(folder);
        let found = names.iter().find(|name| folder.join(name).exists()).unwrap_or(&names[0]);
        folder.join(found)
    };
    Ok(Some(match id {
        "claude" => (claude_state()?, "mcpServers"),
        "codex" => (base("CODEX_HOME", ".codex")?.join("config.toml"), "mcp_servers"),
        // Its Code tab is Claude Code and has the account's settings; this file is for the other chats.
        "claude-desktop" if cfg!(target_os = "macos") => {
            (home.join("Library/Application Support/Claude/claude_desktop_config.json"), "mcpServers")
        }
        "cursor" => (home.join(".cursor/mcp.json"), "mcpServers"),
        "vscode" => {
            let folder = if cfg!(target_os = "macos") {
                home.join("Library/Application Support/Code/User")
            } else if cfg!(windows) {
                PathBuf::from(env::var_os("APPDATA").context("APPDATA is not set")?).join("Code/User")
            } else {
                home.join(".config/Code/User")
            };
            (folder.join("mcp.json"), "servers")
        }
        "copilot-cli" => (home.join(".copilot/mcp-config.json"), "mcpServers"),
        "gemini" => (home.join(".gemini/settings.json"), "mcpServers"),
        "qwen" => (home.join(".qwen/settings.json"), "mcpServers"),
        "opencode" => (pick(".config/opencode", ["opencode.json", "opencode.jsonc"]), "mcp"),
        "kilo" => (pick(".config/kilo", ["kilo.jsonc", "kilo.json"]), "mcp"),
        "cline" => (home.join(".cline/data/settings/cline_mcp_settings.json"), "mcpServers"),
        "junie" => (home.join(".junie/mcp/mcp.json"), "mcpServers"),
        "kiro" => (home.join(".kiro/settings/mcp.json"), "mcpServers"),
        "warp" => (home.join(".warp/.mcp.json"), "mcpServers"),
        "droid" => (home.join(".factory/mcp.json"), "mcpServers"),
        "antigravity" => (home.join(".gemini/config/mcp_config.json"), "mcpServers"),
        // Only their paths outside Windows are confirmed.
        "zed" if cfg!(unix) => (home.join(".config/zed/settings.json"), "context_servers"),
        "windsurf" if cfg!(unix) => (home.join(".config/devin/mcp_config.json"), "mcpServers"),
        "amp" if cfg!(unix) => (home.join(".config/amp/settings.json"), "amp.mcpServers"),
        "goose" if cfg!(unix) => (home.join(".config/goose/config.yaml"), "extensions"),
        // Roo Code and Continue have no confirmed file that is safe to merge.
        _ => return Ok(None),
    }))
}

/// The folder where the agent looks for the account's skills.
pub(crate) fn skills_folder(id: &str) -> Result<Option<PathBuf>> {
    let home = home()?;
    Ok(Some(match id {
        "claude" => claude_folder()?.join("skills"),
        "vscode" => home.join(".copilot/skills"),
        "cline" => home.join(".cline/skills"),
        "antigravity" => home.join(".gemini/config/skills"),
        "codex" | "cursor" | "copilot-cli" | "gemini" | "opencode" | "zed" | "windsurf" | "kilo" | "junie"
        | "goose" | "qwen" | "kiro" | "warp" | "droid" => home.join(".agents/skills"),
        _ => return Ok(None),
    }))
}

pub(crate) fn hooks_file(agent: Agent) -> Result<PathBuf> {
    Ok(match agent {
        Agent::Claude => claude_folder()?.join("settings.json"),
        Agent::Codex => base("CODEX_HOME", ".codex")?.join("hooks.json"),
    })
}

/// Where Claude Code looks for the account's subagents.
pub(crate) fn helpers_folder() -> Result<PathBuf> {
    let folder = claude_folder()?.join("agents");
    check_place(&folder)?;
    Ok(folder)
}

/// Checked for links that lead elsewhere.
pub(crate) fn claude_settings() -> Result<PathBuf> {
    let path = hooks_file(Agent::Claude)?;
    check_place(&path)?;
    Ok(path)
}

/// Links are followed only inside the home folder, or the folder the person chose for the agent.
pub(crate) fn check_place(path: &Path) -> Result<()> {
    let mut allowed = vec![home()?];
    allowed.extend(
        ["CLAUDE_CONFIG_DIR", "CODEX_HOME", "APPDATA"].iter().filter_map(env::var_os).map(PathBuf::from),
    );
    let allowed: Vec<_> = allowed.iter().filter_map(|dir| fs::canonicalize(dir).ok()).collect();
    for part in path.ancestors() {
        if fs::symlink_metadata(part).is_err() {
            continue;
        }
        let real = fs::canonicalize(part)
            .with_context(|| format!("{} is a broken link; nothing was changed", part.display()))?;
        // A chosen folder that does not exist yet has only its parents to look at.
        let is_parent = allowed.is_empty() || env_folder_below(part);
        ensure!(
            is_parent || allowed.iter().any(|dir| real.starts_with(dir)),
            "{} is a link that leaves your home folder; nothing was changed",
            path.display()
        );
        break;
    }
    Ok(())
}

fn env_folder_below(part: &Path) -> bool {
    ["CLAUDE_CONFIG_DIR", "CODEX_HOME"]
        .iter()
        .filter_map(env::var_os)
        .any(|dir| !Path::new(&dir).exists() && Path::new(&dir).starts_with(part))
}

fn known_name(id: &str) -> Result<&'static str> {
    known_names()
        .find(|(known, _)| *known == id)
        .map(|(_, name)| name)
        .with_context(|| format!("Memorie does not know '{id}'; 'memorie agents' lists the ones it knows"))
}

/// Adds or updates everything for `id` in the person's account. Running it again changes nothing.
pub fn install(id: &str, launcher: &Path) -> Result<Installed> {
    install_with(id, launcher, &Savings::default())
}

/// The same, choosing which savings Claude Code gets.
pub fn install_with(id: &str, launcher: &Path, savings: &Savings) -> Result<Installed> {
    install_beside(id, launcher, savings, None)
}

/// What a person reads after `set_up`, a line for each thing to know.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct SetUp {
    /// How many agents have the memory now.
    pub ready: usize,
    pub lines: Vec<String>,
}

/// Claude Code and the chats of Claude Desktop are one Claude for most people.
fn partner(id: &str) -> Option<&'static str> {
    match id {
        "claude" => Some("claude-desktop"),
        "claude-desktop" => Some("claude"),
        _ => None,
    }
}

/// Installs Memorie in `id`. Claude Code and Claude Desktop are set up together when both are on this computer,
/// except the one the person took Memorie out of. `launcher` is what `install_launcher` or `launcher` returns.
pub fn set_up(id: &str, launcher: &Path, savings: &Savings) -> Result<SetUp> {
    let mut all = SetUp::default();
    all.add(known_name(id)?, install_with(id, launcher, savings)?);
    let is_here = |other: &str| crate::clients().iter().any(|client| client.id == other && client.detected);
    if let Some(other) = partner(id).filter(|other| is_here(other) && !repair::was_removed(other)) {
        // One the person had asked for by its name stays when the other goes.
        let is_own = installed(other) && !repair::came_with(other, id);
        let done = if is_own { install(other, launcher) } else { install_beside(other, launcher, &Savings::default(), Some(id)) };
        match done {
            Ok(done) => all.add(known_name(other)?, done),
            Err(error) => all.lines.push(format!("{} is not ready: {error:#}.", known_name(other)?)),
        }
    }
    Ok(all)
}

impl SetUp {
    fn add(&mut self, name: &str, done: Installed) {
        let parts: Vec<_> = [(done.mcp, "MCP server"), (done.skills, "skills"), (done.hooks, "hooks")]
            .into_iter()
            .filter_map(|(is_done, part)| is_done.then_some(part))
            .collect();
        self.ready += usize::from(done.mcp);
        self.lines.push(if done.mcp {
            format!("{name} is ready: {}.", parts.join(", "))
        } else {
            format!("{name} is not ready. Installed: {}.", parts.join(", "))
        });
        self.lines.extend(done.notes.into_iter().map(|note| format!("  {note}")));
    }
}

fn install_beside(id: &str, launcher: &Path, savings: &Savings, with: Option<&str>) -> Result<Installed> {
    savings.check()?;
    let name = known_name(id)?;
    let exe = hooks::text(launcher)?;
    let Some((file, key)) = server_file(id)? else {
        bail!("Memorie cannot install itself in {name} yet. Open Memorie, choose {name} and then Manual");
    };
    let mut done = Installed::default();
    let agent = id.parse::<Agent>().ok();
    let skills = skills_folder(id)?;

    // Everything is read and checked before the first write.
    check_place(&file)?;
    if id == "claude" {
        ensure!(claude_entry(&file)?.is_none_or(|entry| is_our_entry(&entry)), FOREIGN);
    }
    if let Some(folder) = &skills {
        for (skill, _) in SKILLS {
            let path = folder.join(skill).join("SKILL.md");
            check_place(&path)?;
            ensure!(
                read(&path)?.is_none_or(|text| is_our_skill(skill, &text)),
                "{} belongs to something else; rename it and try again",
                path.display()
            );
        }
    }
    let hook = agent
        .map(|agent| -> Result<_> {
            let path = hooks_file(agent)?;
            check_place(&path)?;
            let text = hooks::hooks_text(&path, agent, Some(exe))?.unwrap_or_default();
            Ok((path, text))
        })
        .transpose()?;

    match add_server(id, &file, key, exe) {
        Ok(()) => done.mcp = true,
        Err(error) if id == "claude" => done.notes.push(format!("The MCP server is not connected: {error:#}")),
        Err(error) => return Err(error),
    }
    if let Some(folder) = skills {
        for (skill, text) in SKILLS {
            write(&folder.join(skill).join("SKILL.md"), text)?;
        }
        done.skills = true;
    }
    if let Some((path, text)) = hook {
        write(&path, &text)?;
        done.hooks = true;
        if id == "claude" {
            // Nothing else depends on them.
            match set_savings(&path, savings) {
                Ok(notes) => done.notes.extend(notes),
                Err(error) => done.notes.push(format!("The savings were not changed: {error:#}")),
            }
        }
    }
    match id {
        "codex" => done.notes.push("Codex asks once to trust Memorie's hooks: open /hooks and accept them.".into()),
        "claude-desktop" => done.notes.push("Quit Claude Desktop and open it again, so that its chats use Memorie too.".into()),
        "amp" => done.notes.push("Approve it once: amp mcp approve memorie".into()),
        _ => {}
    }
    // Only the repairs need it.
    if let Err(error) = repair::note_install(id, exe, with) {
        done.notes.push(format!("Memorie could not note what it installed, so it cannot repair it by itself: {error:#}"));
    }
    Ok(done)
}

/// Adds or updates the MCP server in the account's settings.
pub(crate) fn add_server(id: &str, file: &Path, key: &str, exe: &str) -> Result<()> {
    if id == "claude" {
        return add_to_claude(file, exe);
    }
    let old = read(file)?.unwrap_or_default();
    let new = with_server(id, key, &old, exe).with_context(|| format!("{} was not changed", file.display()))?;
    write(file, &new)
}

fn set_savings(settings: &Path, wanted: &Savings) -> Result<Vec<String>> {
    if savings::is_off(settings, wanted)? {
        savings::turn_off(&home()?, settings, helpers_folder().ok().as_deref())?;
        return Ok(vec!["Only the memory, as you chose. 'memorie install claude --savings' adds what spends less.".into()]);
    }
    let mut notes = savings::add(settings, &helpers_folder()?, wanted)?;
    let active = savings()?;
    if !active.is_empty() {
        notes.insert(0, format!("To spend less: {}. '--no-savings' leaves them out.", active.join("; ")));
    }
    Ok(notes)
}

/// The savings that work now in the account's Claude Code.
pub fn savings() -> Result<Vec<String>> {
    savings::active(&claude_settings()?, &helpers_folder()?)
}

/// Removes exactly what `install` added, also from the partner that `set_up` brought with it.
/// Returns the names of those it left.
pub fn uninstall(id: &str) -> Result<Vec<&'static str>> {
    let other = partner(id).filter(|other| repair::came_with(other, id));
    let mut names = vec![known_name(id)?];
    let outcome = uninstall_one(id, None);
    if let Some(other) = other {
        uninstall_one(other, Some(id))?;
        names.push(known_name(other)?);
    }
    outcome.map(|()| names)
}

fn uninstall_one(id: &str, with: Option<&str>) -> Result<()> {
    known_name(id)?;
    // First, so that nothing puts back what is left when this stops halfway.
    repair::note_uninstall(id, with)?;
    let Some((file, key)) = server_file(id)? else { return Ok(()) };
    check_place(&file)?;
    let home = home()?;
    if let Ok(agent) = id.parse::<Agent>() {
        let path = hooks_file(agent)?;
        check_place(&path)?;
        if agent == Agent::Claude {
            // Memorie never wrote through a link that leaves the home folder.
            savings::take_out(&home, &path, helpers_folder().ok().as_deref())?;
        }
        match hooks::hooks_text(&path, agent, None)? {
            Some(text) => write(&path, &text)?,
            None => clear(&home, &path)?,
        }
    }
    // Without Claude Code's command the rest is still removed, and the error is told at the end.
    let mut outcome = Ok(());
    if id == "claude" {
        outcome = claude_entry(&file).and_then(|entry| match entry {
            Some(entry) if is_our_entry(&entry) => run_claude(&["mcp", "remove", "--scope", "user", NAME]),
            _ => Ok(()),
        });
    } else if let Some(old) = read(&file)? {
        let new = without_server(id, key, &old)
            .with_context(|| format!("{} was not changed", file.display()))?;
        if new != old && new.trim().is_empty() {
            clear(&home, &file)?;
        } else {
            write(&file, &new)?;
        }
    }
    let Some(folder) = skills_folder(id)? else { return outcome };
    // Several agents read the same folder.
    let is_shared = known_names().any(|(other, _)| {
        other != id && installed(other) && skills_folder(other).is_ok_and(|used| used.as_ref() == Some(&folder))
    });
    if !is_shared {
        for (skill, _) in SKILLS {
            let path = folder.join(skill).join("SKILL.md");
            check_place(&path)?;
            if read(&path)?.is_some_and(|text| is_our_skill(skill, &text)) {
                remove(&home, &path)?;
            }
        }
    }
    outcome
}

/// Deletes a file Memorie made. A link was the person's, so it stays and its file is left empty.
fn clear(home: &Path, path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(found) if found.is_symlink() => write(path, ""),
        Ok(_) => remove(home, path),
        Err(_) => Ok(()),
    }
}

/// The account has our server for this agent. Only reads.
pub fn installed(id: &str) -> bool {
    let Ok(Some((file, key))) = server_file(id) else { return false };
    let Ok(Some(text)) = read(&file) else { return false };
    match shape(id) {
        Some(Shape::Toml) => codex_table(&text).is_some_and(|(_, _, ours)| ours),
        Some(Shape::GooseYaml) => goose_entry(&text).is_some_and(|(_, _, ours)| ours),
        _ => jsonc::parse(&text).is_ok_and(|settings| hooks::server(&settings, key).is_some()),
    }
}

pub(crate) fn is_our_skill(name: &str, text: &str) -> bool {
    text.trim_start().starts_with(&format!("---\nname: {name}\n")) && (text.contains("memory_") || text.contains("memorie share"))
}

fn is_our_entry(entry: &Value) -> bool {
    entry["command"].as_str().is_some_and(is_program)
}

// Claude Code: its file also holds the account, so its own command changes it.

fn claude_entry(file: &Path) -> Result<Option<Value>> {
    Ok(read_json(file)?.get("mcpServers").and_then(|servers| servers.get(NAME)).cloned())
}

fn add_to_claude(file: &Path, exe: &str) -> Result<()> {
    if let Some(entry) = claude_entry(file)? {
        ensure!(is_our_entry(&entry), FOREIGN);
        if entry["command"] == exe && entry["args"] == json!(["mcp"]) {
            return Ok(());
        }
        ensure!(program("claude").is_some(), "the 'claude' command was not found");
        run_claude(&["mcp", "remove", "--scope", "user", NAME])?;
    }
    run_claude(&["mcp", "add", "--scope", "user", NAME, "--", exe, "mcp"])
}

fn run_claude(args: &[&str]) -> Result<()> {
    let claude = program("claude")
        .context("the 'claude' command was not found; install Claude Code's command line and run this again")?;
    let output = Command::new(&claude)
        .args(args)
        .current_dir(home()?)
        .stdin(Stdio::null())
        .output()
        .context("cannot run 'claude'")?;
    ensure!(
        output.status.success(),
        "Claude Code refused: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

// The rest: their settings files

fn with_server(id: &str, key: &str, old: &str, exe: &str) -> Result<String> {
    let shape = shape(id).context("unknown agent")?;
    let args = ["mcp".to_owned()];
    match shape {
        Shape::Toml => {
            valid_toml(old)?;
            let new = with_codex_table(old, exe)?;
            let settings = valid_toml(&new)?;
            let command = settings.get(key).and_then(|servers| servers.get(NAME)?.get("command")?.as_str());
            ensure!(command == Some(exe), "it is written in a way Memorie does not change");
            Ok(new)
        }
        Shape::GooseYaml => with_goose_entry(old, &shape.text(exe, &args)),
        _ => {
            let settings = jsonc::parse(old)?;
            let mut entry = settings.get(key).and_then(|servers| servers.get(NAME)).cloned();
            if entry.is_some() && hooks::server(&settings, key).is_none() {
                bail!("'{key}' already has another server named 'memorie'; rename it and try again");
            }
            let fields = shape.entry(exe, &args);
            // Fields the person added stay.
            match entry.as_mut().and_then(Value::as_object_mut) {
                Some(entry) => entry.extend(fields.as_object().cloned().unwrap_or_default()),
                None => entry = Some(fields),
            }
            jsonc::set(old, key, NAME, &entry.unwrap_or_default())
        }
    }
}

fn without_server(id: &str, key: &str, old: &str) -> Result<String> {
    match shape(id) {
        Some(Shape::Toml) => {
            valid_toml(old)?;
            let new = without_codex_table(old);
            valid_toml(&new)?;
            Ok(new)
        }
        Some(Shape::GooseYaml) => Ok(without_goose_entry(old)),
        _ => {
            let settings = jsonc::parse(old)?;
            if hooks::server(&settings, key).is_none() {
                return Ok(old.to_owned());
            }
            jsonc::unset(old, key, NAME)
        }
    }
}

/// Where our table starts and ends, and whether it runs Memorie. Codex rewrites this file and moves
/// comments, so the table is found by its name and not by marks around it.
fn codex_table(text: &str) -> Option<(usize, usize, bool)> {
    table(text, "[mcp_servers.memorie]", false)
}

fn table(text: &str, header: &str, is_prefix: bool) -> Option<(usize, usize, bool)> {
    let (mut at, mut start, mut end, mut ours) = (0, None, 0, false);
    for line in text.split_inclusive('\n') {
        let compact: String = line.chars().filter(|c| !c.is_whitespace() && *c != '"' && *c != '\'').collect();
        let is_header = if is_prefix { compact.starts_with(header) } else { compact.split('#').next() == Some(header) };
        if start.is_some() && line.starts_with('[') {
            break;
        } else if start.is_none() && is_header {
            start = Some(at);
        } else if start.is_some()
            && let Some(command) = line.trim().strip_prefix("command")
        {
            let command = command.trim_start().trim_start_matches('=').trim();
            ours |= is_program(command.trim_matches(['"', '\'']));
        }
        at += line.len();
        if start.is_some() && !line.trim().is_empty() && !line.starts_with('#') {
            end = at;
        }
    }
    start.map(|start| (start, end, ours))
}

pub(crate) fn valid_toml(text: &str) -> Result<toml::Table> {
    text.parse().map_err(|error: toml::de::Error| anyhow::anyhow!("it is not valid TOML: {}", error.message()))
}

fn with_codex_table(old: &str, exe: &str) -> Result<String> {
    let fields = format!("command = {}\nargs = [\"mcp\"]\n", json!(exe));
    if let Some((start, end, ours)) = codex_table(old) {
        ensure!(ours, "it already has another server named 'memorie'; rename it and try again");
        let mut lines = old[start..end].split_inclusive('\n');
        let mut new = lines.next().unwrap_or_default().to_owned();
        new += &fields;
        for line in lines {
            let name = line.split('=').next().unwrap_or_default().trim();
            if name == "args" {
                ensure!(line.contains(']'), "the 'memorie' server is written on several lines; remove it and try again");
            } else if name != "command" {
                new += line;
            }
        }
        if !old[..end].ends_with('\n') {
            new.truncate(new.trim_end().len());
        }
        return Ok(format!("{}{new}{}", &old[..start], &old[end..]));
    }
    // Refuses the other ways to write a server, where a second table would break the file.
    add_codex_server(old, exe, &[])?;
    let gap = if old.is_empty() { "" } else if old.ends_with('\n') { "\n" } else { "\n\n" };
    Ok(like_before(old, format!("{old}{gap}[mcp_servers.memorie]\n{fields}")))
}

/// `new` without a final newline when `old` had none, which is how removing it knows.
fn like_before(old: &str, new: String) -> String {
    if old.is_empty() || old.ends_with('\n') { new } else { new.trim_end().to_owned() }
}

fn without_codex_table(old: &str) -> String {
    let mut text = old.to_owned();
    if !codex_table(old).is_some_and(|(_, _, ours)| ours) {
        return text;
    }
    // Its own sub-tables would be an incomplete server without it.
    for (header, is_prefix) in [("[mcp_servers.memorie]", false), ("[mcp_servers.memorie.", true)] {
        while let Some((start, end, _)) = table(&text, header, is_prefix) {
            let before = &text[..start];
            // Ours has no final newline when the file had none.
            let before = if text.ends_with('\n') { before } else { before.strip_suffix("\n\n").unwrap_or(before) };
            let before = if before.ends_with("\n\n") { &before[..before.len() - 1] } else { before };
            text = format!("{before}{}", &text[end..]);
        }
    }
    text
}

/// Our lines under `extensions:`.
pub(crate) fn goose_entry(text: &str) -> Option<(usize, usize, bool)> {
    let (mut at, mut inside, mut start, mut end, mut depth, mut ours) = (0, false, None, 0, 0, false);
    for line in text.split_inclusive('\n') {
        let indent = line.len() - line.trim_start().len();
        let is_blank = line.trim().is_empty();
        if start.is_some() && !is_blank && indent <= depth {
            break;
        }
        if start.is_some() {
            if let Some(command) = line.trim().strip_prefix("cmd:") {
                ours |= is_program(command.trim().trim_matches(['"', '\'']));
            }
        } else if !is_blank && indent == 0 {
            inside = line.trim_end() == "extensions:";
        } else if inside && line.trim() == "memorie:" {
            (start, depth) = (Some(at), indent);
        }
        at += line.len();
        if start.is_some() && !is_blank {
            end = at;
        }
    }
    start.map(|start| (start, end, ours))
}

fn with_goose_entry(old: &str, whole: &str) -> Result<String> {
    ensure!(!old.lines().any(|line| line.starts_with('\t')), "it is not valid YAML: a line starts with a tab");
    let mut text = old.to_owned();
    if let Some((_, _, ours)) = goose_entry(old) {
        ensure!(ours, "it already has another extension named 'memorie'; rename it and try again");
        text = without_goose_entry(old);
    }
    let entry = whole.strip_prefix("extensions:\n").unwrap_or(whole);
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        at += line.len();
        if line.trim_end() == "extensions:" && line.ends_with('\n') {
            let next = text[at..].lines().find(|line| !line.trim().is_empty() && !line.trim().starts_with('#'));
            let indent = next.map_or(2, |line| line.len() - line.trim_start().len());
            ensure!(indent == 2 || indent == 0 && next.is_some_and(|line| !line.starts_with('-')),
                "its extensions are written in a way Memorie does not change");
            return Ok(format!("{}{entry}{}", &text[..at], &text[at..]));
        }
        ensure!(!line.starts_with("extensions"), "its extensions are written in a way Memorie does not change");
    }
    let gap = if text.is_empty() || text.ends_with('\n') { "" } else { "\n" };
    Ok(like_before(old, format!("{text}{gap}{whole}")))
}

fn without_goose_entry(old: &str) -> String {
    let Some((start, end, true)) = goose_entry(old) else { return old.to_owned() };
    let (before, after) = (&old[..start], &old[end..]);
    let has_newline = !after.is_empty() || old.ends_with('\n');
    // A list left empty at the end of the file is one Memorie wrote.
    match before.strip_suffix("extensions:\n") {
        Some(before) if after.trim().is_empty() => {
            let before = if has_newline { before } else { before.strip_suffix('\n').unwrap_or(before) };
            format!("{before}{after}")
        }
        _ => format!("{before}{after}"),
    }
}
