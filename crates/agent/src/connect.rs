//! Adds Memorie to a project's own agent configuration, and takes it out again.

use crate::{Agent, hook::PARTS, jsonc, launch};
use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const NAME: &str = "memorie";
const BLOCK_START: &str = "# memorie:start";
const BLOCK_END: &str = "# memorie:end";
const TIMEOUT_SECONDS: u32 = 10;
const PART: &str = " --part ";

const CLAUDE_SETTINGS: &str = ".claude/settings.local.json";
const CLAUDE_MCP: &str = ".mcp.json";
const CODEX_HOOKS: &str = ".codex/hooks.json";
const CODEX_CONFIG: &str = ".codex/config.toml";

/// Hook events with the tools they are limited to.
fn events(agent: Agent) -> &'static [(&'static str, Option<&'static str>)] {
    match agent {
        Agent::Claude => &[
            ("SessionStart", None),
            ("SubagentStart", Some("general-purpose|workflow-subagent|memorie-light|memorie-full|claude")),
            ("UserPromptSubmit", None),
            ("PreToolUse", Some("Edit|MultiEdit|Write|NotebookEdit")),
            ("PostToolUse", Some("Bash|Edit|MultiEdit|Write|NotebookEdit|mcp__memorie__memory_note")),
            ("PostToolUseFailure", Some("Bash")),
            ("PreCompact", None),
            ("Stop", None),
        ],
        Agent::Codex => &[
            ("SessionStart", None),
            ("UserPromptSubmit", None),
            ("PreToolUse", Some("^apply_patch$")),
            ("PostToolUse", Some("^(Bash|apply_patch)$")),
            ("Stop", None),
        ],
    }
}

/// A project may come from someone else, so a link in it must not lead to the user's own settings.
pub(crate) fn stays_inside(root: &Path, files: &[&str]) -> Result<()> {
    let root = fs::canonicalize(root).context("cannot open the project")?;
    for file in files {
        let mut path = root.clone();
        for part in Path::new(file) {
            path.push(part);
            let is_link = fs::symlink_metadata(&path).is_ok_and(|found| found.is_symlink());
            if is_link && !fs::canonicalize(&path).is_ok_and(|real| real.starts_with(&root)) {
                bail!("{file} is a link that leaves the project; nothing was changed");
            }
        }
    }
    Ok(())
}

fn files(agent: Agent) -> [&'static str; 2] {
    match agent {
        Agent::Claude => [CLAUDE_SETTINGS, CLAUDE_MCP],
        Agent::Codex => [CODEX_HOOKS, CODEX_CONFIG],
    }
}

fn hooks_file(agent: Agent) -> &'static str {
    files(agent)[0]
}

/// Adds Memorie to the project's configuration for `agent`. Returns the files it uses.
pub fn connect(root: &Path, agent: Agent, exe: &Path) -> Result<Vec<PathBuf>> {
    let exe = text(exe)?;
    stays_inside(root, &files(agent))?;

    let hooks = hooks_file(agent);
    let mut settings = read_json(&root.join(hooks))?;
    add_hooks(&mut settings, agent, if is_tracked(root, hooks) { NAME } else { exe })?;

    // Everything is prepared before the first write, so a bad file leaves the rest untouched.
    let mut files = Vec::new();
    match agent {
        Agent::Claude => {
            allow_server(&mut settings)?;
            let mut mcp = read_json(&root.join(CLAUDE_MCP))?;
            let (program, args) = command_line(root, CLAUDE_MCP, exe)?;
            add_server(&mut mcp, "mcpServers", json!({"command": program, "args": args}))?;
            files.push((hooks, settings_text(root, hooks, &settings)?));
            files.push((CLAUDE_MCP, settings_text(root, CLAUDE_MCP, &mcp)?));
        }
        Agent::Codex => {
            let config = read(&root.join(CODEX_CONFIG))?.unwrap_or_default();
            let (program, args) = command_line(root, CODEX_CONFIG, exe)?;
            files.push((hooks, settings_text(root, hooks, &settings)?));
            files.push((CODEX_CONFIG, add_codex_server(&config, &program, &args)?));
        }
    }

    let names: Vec<&str> = files.iter().map(|(file, _)| *file).collect();
    keep_out_of_git(root, &names)?;
    for (file, content) in &files {
        write(&root.join(file), content)?;
    }
    Ok(files.iter().map(|(file, _)| root.join(file)).collect())
}

/// Removes only what `connect` added.
pub fn disconnect(root: &Path, agent: Agent) -> Result<()> {
    stays_inside(root, &files(agent))?;
    let hooks = root.join(hooks_file(agent));
    let mut settings = read_json(&hooks)?;
    remove_hooks(&mut settings, agent);
    match agent {
        Agent::Claude => {
            if let Some(servers) = settings.get_mut("enabledMcpjsonServers").and_then(Value::as_array_mut) {
                servers.retain(|server| server != NAME);
                if servers.is_empty() {
                    remove_key(&mut settings, "enabledMcpjsonServers");
                }
            }
            let path = root.join(CLAUDE_MCP);
            let mut mcp = read_json(&path)?;
            // VS Code reads the same file and its entry carries a type.
            let shared = server(&mcp, "mcpServers").is_some_and(|entry| entry.get("type").is_some());
            save_or_remove(root, CLAUDE_SETTINGS, &settings)?;
            if shared {
                return show_to_git(root, &[CLAUDE_SETTINGS]);
            }
            remove_server(&mut mcp, "mcpServers");
            save_or_remove(root, CLAUDE_MCP, &mcp)?;
        }
        Agent::Codex => {
            save_or_remove(root, CODEX_HOOKS, &settings)?;
            let path = root.join(CODEX_CONFIG);
            if let Some(config) = read(&path)? {
                let rest = without_block(&config);
                if rest.trim().is_empty() && !is_tracked(root, CODEX_CONFIG) {
                    remove(root, &path)?;
                } else if rest != config {
                    write(&path, &rest)?;
                }
            }
        }
    }
    show_to_git(root, &files(agent))
}

pub fn status(root: &Path, agent: Agent) -> bool {
    read_json(&root.join(hooks_file(agent))).is_ok_and(|settings| {
        // Settings written before Memorie answered these events still work without them.
        events(agent).iter().filter(|(event, _)| !matches!(*event, "PreCompact" | "SubagentStart")).all(|(event, _)| {
            settings["hooks"][event].as_array().is_some_and(|groups| {
                groups
                    .iter()
                    .filter_map(|group| group["hooks"].as_array())
                    .flatten()
                    .any(|hook| is_ours(hook, agent))
            })
        })
    })
}

// Hooks

pub(crate) fn add_hooks(settings: &mut Value, agent: Agent, program: &str) -> Result<()> {
    remove_hooks(settings, agent);
    let command = format!("{} hook {agent}", shell_quote(program));
    let hooks = child(settings, "hooks")?;
    for (event, matcher) in events(agent) {
        let mut group = json!({"hooks": [
            {"type": "command", "command": command, "timeout": TIMEOUT_SECONDS}
        ]});
        // Each command brings a limited text, and a chat that starts needs more than one.
        if agent == Agent::Claude && *event == "UserPromptSubmit" {
            let more = (2..=PARTS).map(|part| json!({"type": "command", "command": format!("{command}{PART}{part}"), "timeout": TIMEOUT_SECONDS}));
            group["hooks"].as_array_mut().into_iter().for_each(|list| list.extend(more.clone()));
        }
        if let Some(matcher) = matcher {
            group["matcher"] = (*matcher).into();
        }
        hooks
            .entry(*event)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .with_context(|| format!("'hooks.{event}' is not a list"))?
            .push(group);
    }
    Ok(())
}

pub(crate) fn remove_hooks(settings: &mut Value, agent: Agent) {
    let Some(hooks) = settings.get_mut("hooks").and_then(Value::as_object_mut) else {
        return;
    };
    let mut emptied = Vec::new();
    for (event, groups) in hooks.iter_mut() {
        let Some(groups) = groups.as_array_mut() else { continue };
        let before = groups.len();
        groups.retain_mut(|group| {
            let Some(list) = group.get_mut("hooks").and_then(Value::as_array_mut) else {
                return true;
            };
            let count = list.len();
            list.retain(|hook| !is_ours(hook, agent));
            list.len() == count || !list.is_empty()
        });
        if groups.is_empty() && before > 0 {
            emptied.push(event.clone());
        }
    }
    for event in &emptied {
        hooks.shift_remove(event);
    }
    if hooks.is_empty() && !emptied.is_empty() {
        remove_key(settings, "hooks");
    }
}

/// The account's hooks file with our hooks added, or removed when there is no `program`, and every
/// other byte as it was. Returns nothing when only what Memorie wrote was in it.
pub(crate) fn hooks_text(path: &Path, agent: Agent, program: Option<&str>) -> Result<Option<String>> {
    // Checked here for a clear error that names the file.
    read_json(path)?;
    let old = read(path)?.map(|old| if program.is_some() { launch::without_hook(&old).unwrap_or(old) } else { old });
    hooks_in(old, agent, program)
}

fn hooks_in(old: Option<String>, agent: Agent, program: Option<&str>) -> Result<Option<String>> {
    let Some(old) = old.filter(|old| program.is_none() || !old.trim().is_empty()) else {
        let Some(program) = program else { return Ok(None) };
        let mut settings = json!({});
        add_hooks(&mut settings, agent, program)?;
        return Ok(Some(format!("{settings:#}\n")));
    };
    let settings = jsonc::parse(&old)?;
    let mut wanted = settings.clone();
    match program {
        Some(program) => add_hooks(&mut wanted, agent, program)?,
        None => remove_hooks(&mut wanted, agent),
    }
    if wanted == settings {
        return Ok(Some(old));
    }
    // Those of an earlier version go first, so that what is written now can be removed whole again.
    let mut rest = settings.clone();
    remove_hooks(&mut rest, agent);
    if program.is_some() && rest != settings {
        return hooks_in(hooks_in(Some(old), agent, None)?, agent, program);
    }
    let is_whole_file = old == format!("{settings:#}\n");
    if program.is_none() && is_whole_file && wanted.as_object().is_some_and(Map::is_empty) {
        return Ok(None);
    }
    let exact = || {
        let mut text = old.clone();
        if settings.as_object().is_some_and(Map::is_empty) {
            return Some(jsonc::add(&old, old.find('{')?, "hooks", &wanted["hooks"]));
        }
        // One member Memorie wrote whole has no space after its first name.
        let is_member = |text: &str| {
            let (_, hooks, _) = member(text, text.find('{')?, "hooks")?;
            text[hooks..].starts_with("{\"SessionStart\":[{").then_some(())
        };
        if settings.get("hooks").is_none() || wanted.get("hooks").is_none() && is_member(&text).is_some() {
            return edited(&old, &wanted);
        }
        let ours = |group: &Value| {
            group["hooks"].as_array().is_some_and(|list| !list.is_empty() && list.iter().all(|hook| is_ours(hook, agent)))
        };
        for (event, _) in events(agent) {
            text = jsonc::remove_hook(&text, event, ours)?;
            let had_any = settings["hooks"][event].as_array().is_some_and(|list| !list.is_empty());
            if program.is_none() && had_any {
                text = jsonc::drop_empty_event(&text, event)?;
            }
        }
        if program.is_none() && wanted.get("hooks").is_none() {
            text = jsonc::drop_empty_hooks(&text)?;
        }
        if let Some(program) = program {
            let mut new = json!({});
            add_hooks(&mut new, agent, program).ok()?;
            for (event, _) in events(agent) {
                text = jsonc::add_hook(&text, event, &new["hooks"][event][0])?;
            }
        }
        // Lists that were already empty stay, so they do not count.
        let filled = |mut value: Value| {
            if let Some(hooks) = value.get_mut("hooks").and_then(Value::as_object_mut) {
                hooks.retain(|_, list| list.as_array().is_none_or(|list| !list.is_empty()));
                if hooks.is_empty() {
                    remove_key(&mut value, "hooks");
                }
            }
            value
        };
        (filled(serde_json::from_str(&text).ok()?) == filled(wanted.clone())).then_some(text)
    };
    match exact() {
        Some(text) => Ok(Some(text)),
        None => changed(&old, &wanted).map(Some),
    }
}

pub(crate) fn is_ours(hook: &Value, agent: Agent) -> bool {
    hook["command"]
        .as_str()
        .map(|command| command.rsplit_once(PART).filter(|(_, part)| part.parse::<usize>().is_ok()).map_or(command, |(command, _)| command))
        .and_then(|command| command.strip_suffix(&format!(" hook {agent}")))
        .map(|program| program.trim_matches(['\'', '"']))
        .is_some_and(is_program)
}

pub(crate) fn is_program(path: &str) -> bool {
    matches!(path.rsplit(['/', '\\']).next(), Some("memorie" | "memorie.exe"))
}

pub(crate) fn shell_quote(text: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+:@%".contains(c);
    if !text.is_empty() && text.chars().all(plain) {
        text.to_owned()
    } else if cfg!(windows) {
        format!("\"{text}\"")
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}

// MCP server

pub(crate) fn text(exe: &Path) -> Result<&str> {
    exe.to_str().context("the path is not valid text")
}

/// The program and arguments to write in `file`. A file in git reaches other people, so it must not
/// name this computer's folders.
pub(crate) fn command_line(root: &Path, file: &str, exe: &str) -> Result<(String, Vec<String>)> {
    if is_tracked(root, file) {
        return Ok((NAME.to_owned(), vec!["mcp".to_owned()]));
    }
    Ok((exe.to_owned(), mcp_args(text(root)?)))
}

pub(crate) fn mcp_args(root: &str) -> Vec<String> {
    ["mcp", "--project", root].map(str::to_owned).to_vec()
}

/// Our entry in a settings file, not one the user made with the same name.
pub(crate) fn server<'a>(settings: &'a Value, key: &str) -> Option<&'a Value> {
    let entry = settings.get(key)?.get(NAME)?;
    let command = &entry["command"];
    let program = command.as_str().or_else(|| command[0].as_str())?;
    is_program(program).then_some(entry)
}

/// Adds or updates our entry. Fields the user added to it stay.
pub(crate) fn add_server(settings: &mut Value, key: &str, fields: Value) -> Result<()> {
    let ours = server(settings, key).is_some();
    let servers = child(settings, key)?;
    if servers.contains_key(NAME) && !ours {
        bail!("'{key}' already has another server named '{NAME}'; rename it and try again");
    }
    let entry = servers.entry(NAME).or_insert_with(|| json!({}));
    let entry = object(entry)?;
    if let Value::Object(fields) = fields {
        entry.extend(fields);
    }
    Ok(())
}

pub(crate) fn remove_server(settings: &mut Value, key: &str) {
    if server(settings, key).is_none() {
        return;
    }
    if let Some(servers) = settings.get_mut(key).and_then(Value::as_object_mut) {
        servers.shift_remove(NAME);
        if servers.is_empty() {
            remove_key(settings, key);
        }
    }
}

/// Pre-approves this one server. In folders the user has not trusted yet, Claude still asks once.
fn allow_server(settings: &mut Value) -> Result<()> {
    let servers = object(settings)?
        .entry("enabledMcpjsonServers")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .context("'enabledMcpjsonServers' is not a list")?;
    if !servers.iter().any(|server| server == NAME) {
        servers.push(NAME.into());
    }
    Ok(())
}

pub(crate) fn add_codex_server(config: &str, program: &str, args: &[String]) -> Result<String> {
    let mut config = without_block(config);
    let mut in_servers = false;
    for line in config.lines().map(str::trim) {
        let compact: String =
            line.chars().filter(|c| !c.is_whitespace() && !matches!(c, '"' | '\'')).collect();
        if compact.starts_with('[') {
            in_servers = compact.starts_with("[mcp_servers]");
        }
        if compact.starts_with("[mcp_servers.memorie]")
            || compact.starts_with("[mcp_servers.memorie.")
            || compact.starts_with("mcp_servers.memorie")
            || in_servers && (compact.starts_with("memorie=") || compact.starts_with("memorie."))
        {
            bail!("{CODEX_CONFIG} already has its own 'memorie' server; remove it and try again");
        }
        if compact.starts_with("mcp_servers=") {
            bail!("{CODEX_CONFIG} lists its servers on one line; use [mcp_servers.name] tables");
        }
    }
    if !config.is_empty() && !config.ends_with('\n') {
        config.push('\n');
    }
    // JSON strings and lists of strings are valid TOML.
    let (program, args) = (Value::from(program), Value::from(args));
    Ok(format!(
        "{config}{BLOCK_START}\n[mcp_servers.{NAME}]\ncommand = {program}\nargs = {args}\n{BLOCK_END}\n"
    ))
}

fn without_block(text: &str) -> String {
    let Some(start) = text.find(BLOCK_START) else { return text.to_owned() };
    let Some(length) = text[start..].find(BLOCK_END) else { return text.to_owned() };
    let end = start + length + BLOCK_END.len();
    let rest = text[end..].strip_prefix('\n').unwrap_or(&text[end..]);
    format!("{}{rest}", &text[..start])
}

// Git

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        // A repository's own settings can name a program that git would start here.
        .args(["-c", "core.fsmonitor=false"])
        .arg("-C")
        .arg(root)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

pub(crate) fn is_tracked(root: &Path, file: &str) -> bool {
    git(root, &["ls-files", "--error-unmatch", "--", file]).is_some()
}

const EXCLUDE_NOTE: &str = "# added by memorie";

/// The repository's private exclude file, which is never committed, and the project's folder in it.
fn exclude_file(root: &Path) -> Option<(PathBuf, String)> {
    let prefix = git(root, &["rev-parse", "--show-prefix"])?;
    let file = git(root, &["rev-parse", "--git-path", "info/exclude"])?;
    Some((root.join(file), format!("/{prefix}")))
}

/// Files that hold paths of this computer must not be committed by accident.
pub(crate) fn keep_out_of_git(root: &Path, files: &[&str]) -> Result<()> {
    let Some((exclude, prefix)) = exclude_file(root) else { return Ok(()) };
    let visible = files.iter().filter(|file| {
        !is_tracked(root, file) && git(root, &["check-ignore", "-q", "--", file]).is_none()
    });
    let mut text = read(&exclude)?.unwrap_or_default();
    for file in visible {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text += &format!("{EXCLUDE_NOTE}\n{prefix}{file}\n");
    }
    write(&exclude, &text)
}

/// Undoes `keep_out_of_git`.
pub(crate) fn show_to_git(root: &Path, files: &[&str]) -> Result<()> {
    let Some((exclude, prefix)) = exclude_file(root) else { return Ok(()) };
    let Some(mut text) = read(&exclude)? else { return Ok(()) };
    for file in files {
        text = text.replace(&format!("{EXCLUDE_NOTE}\n{prefix}{file}\n"), "");
    }
    write(&exclude, &text)
}

// Files

pub(crate) fn read(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("cannot read {}", path.display())),
    }
}

pub(crate) fn read_json(path: &Path) -> Result<Value> {
    let text = read(path)?.unwrap_or_default();
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    let value: Value = serde_json::from_str(&text)
        .with_context(|| format!("{} is not valid JSON; nothing was changed", path.display()))?;
    if !value.is_object() {
        bail!("{} is not a JSON object; nothing was changed", path.display());
    }
    Ok(value)
}

/// The new text of a settings file, indented as it was, or the old one if nothing changed.
pub(crate) fn settings_text(root: &Path, file: &str, value: &Value) -> Result<String> {
    changed(&read(&root.join(file))?.unwrap_or_default(), value)
}

/// The same for a text that is not written yet.
pub(crate) fn changed(old: &str, value: &Value) -> Result<String> {
    if serde_json::from_str::<Value>(old).is_ok_and(|old| old == *value) {
        return Ok(old.to_owned());
    }
    if let Some(text) = edited(old, value) {
        return Ok(text);
    }
    let indent = old
        .lines()
        .map(|line| &line[..line.len() - line.trim_start().len()])
        .find(|indent| !indent.is_empty())
        .unwrap_or("  ");
    let formatter = serde_json::ser::PrettyFormatter::with_indent(indent.as_bytes());
    let mut text = Vec::new();
    value.serialize(&mut serde_json::Serializer::with_formatter(&mut text, formatter))?;
    // The file keeps its own way to end lines.
    if old.is_empty() || old.ends_with('\n') {
        text.push(b'\n');
    }
    let text = String::from_utf8(text)?;
    Ok(if old.contains("\r\n") { text.replace('\n', "\r\n") } else { text })
}

/// `old` with one member added or removed and every other byte as it was, when that gives `value`.
fn edited(old: &str, value: &Value) -> Option<String> {
    let now: Value = serde_json::from_str(old).ok()?;
    let root = old.find('{')?;
    let (now, value_map) = (now.as_object()?, value.as_object()?);
    let changed = |key: &&String| now.get(*key) != value_map.get(*key);
    let key = now.keys().chain(value_map.keys()).find(changed)?;
    let (object, name, new) = match (now.get(key), value_map.get(key)) {
        (Some(_), Some(new)) => (member(old, root, key)?.1, NAME, new.get(NAME)),
        (_, new) => (root, key.as_str(), new),
    };
    let text = match (member(old, object, name), new) {
        (None, Some(new)) => {
            let rest = &old[object + 1..];
            let space = &rest[..rest.len() - rest.trim_start().len()];
            format!("{}{space}{}: {new},{rest}", &old[..=object], json!(name))
        }
        (Some((start, _, end)), None) => {
            let before = &old[..start];
            let (head, tail) = match old[end..].trim_start().strip_prefix(',') {
                Some(tail) => (before.trim_end(), tail),
                None => (before.trim_end().strip_suffix(',')?, &old[end..]),
            };
            format!("{head}{tail}")
        }
        _ => return None,
    };
    (serde_json::from_str::<Value>(&text).ok()? == *value).then_some(text)
}

/// Where a member of the object at `object` starts, where its value starts and where it ends.
pub(crate) fn member(text: &str, object: usize, name: &str) -> Option<(usize, usize, usize)> {
    let skip = |at: usize| at + (text[at..].len() - text[at..].trim_start().len());
    let mut at = skip(object + 1);
    while text[at..].starts_with('"') {
        let start = at;
        let mut words = serde_json::Deserializer::from_str(&text[at..]).into_iter::<String>();
        let key = words.next()?.ok()?;
        let value = skip(skip(at + words.byte_offset()) + 1);
        let mut values = serde_json::Deserializer::from_str(&text[value..]).into_iter::<Value>();
        values.next()?.ok()?;
        let end = value + values.byte_offset();
        if key == name {
            return Some((start, value, end));
        }
        at = skip(end);
        if !text[at..].starts_with(',') {
            break;
        }
        at = skip(at + 1);
    }
    None
}

fn object(value: &mut Value) -> Result<&mut Map<String, Value>> {
    value.as_object_mut().context("the configuration is not a JSON object")
}

pub(crate) fn child<'a>(value: &'a mut Value, key: &str) -> Result<&'a mut Map<String, Value>> {
    object(value)?
        .entry(key)
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .with_context(|| format!("'{key}' is not a JSON object"))
}

fn remove_key(value: &mut Value, key: &str) {
    if let Some(fields) = value.as_object_mut() {
        fields.shift_remove(key);
    }
}

/// Deletes a file that only held our settings, and the folders that leaves empty.
pub(crate) fn remove(root: &Path, path: &Path) -> Result<()> {
    fs::remove_file(path)?;
    for folder in path.ancestors().skip(1).take_while(|folder| *folder != root) {
        // Fails when the folder has other files, which is what keeps them.
        if fs::remove_dir(folder).is_err() {
            break;
        }
    }
    Ok(())
}

pub(crate) fn save_or_remove(root: &Path, file: &str, value: &Value) -> Result<()> {
    let path = root.join(file);
    if !path.exists() || read_json(&path)? == *value {
        return Ok(());
    }
    if value.as_object().is_some_and(Map::is_empty) && !is_tracked(root, file) {
        return remove(root, &path);
    }
    write(&path, &settings_text(root, file, value)?)
}

/// Replaces the file in one step, keeping its permissions and following a link to it.
pub(crate) fn write(path: &Path, content: &str) -> Result<()> {
    if let Ok(data) = store::data_dir()
        && path.parent() == Some(data.as_path())
    {
        store::private_dir(&data)?;
    }
    if read(path)?.as_deref() == Some(content) {
        return Ok(());
    }
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let folder = target.parent().context("the file has no folder")?;
    fs::create_dir_all(folder)?;
    let name = target.file_name().context("the file has no name")?.to_string_lossy();
    let temporary = folder.join(format!(".{name}.{}.tmp", std::process::id()));
    let result = (|| -> Result<()> {
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&temporary)?;
        if let Ok(existing) = fs::metadata(&target) {
            file.set_permissions(existing.permissions())?;
        }
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        Ok(fs::rename(&temporary, &target)?)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result.with_context(|| format!("cannot write {}", path.display()))
}

#[cfg(test)]
#[path = "connect_tests.rs"]
mod tests;
