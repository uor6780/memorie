//! Puts back by itself what an install left in an agent and is missing, broken or from an older version.
//!
//! `installed.json` holds what was written and where, which tells a breakage from a choice of the person:
//! - `uninstall` and `--no-savings` stay, and so does a part that was edited.
//! - A server, hook or skill that is gone comes back, because half of Memorie is a breakage.
//! - A subagent that is gone while its folder is there was deleted on purpose, as `savings` notes, so it stays out.
//! - Settings that cannot be read are left alone, and the person is told.

use crate::{
    Agent,
    clients::{self, Shape, known_names, program, shape},
    connect::{self as hooks, is_program, read, read_json, write},
    helpers,
    install::{self, SKILLS, is_our_skill},
    join, jsonc,
    savings::{self, Savings},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SERVER: &str = "MCP server";
const HOOKS: &str = "hooks";
const HELPERS: &str = "subagents";
const SKILL_SET: &str = "skills";

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Record {
    /// By the file with the agent's servers: a person may use several folders for Claude Code.
    agents: BTreeMap<String, Entry>,
    /// By folder, because several agents read the same one.
    skills: BTreeMap<String, Skills>,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Entry {
    agent: String,
    version: String,
    /// The person took Memorie out.
    removed: bool,
    /// The agent whose install brought this one too.
    with: Option<String>,
    /// What was written for each event.
    hooks: BTreeMap<String, Value>,
}

/// The SHA-256 of what was written, by name.
type Skills = BTreeMap<String, String>;

fn record_file() -> Result<PathBuf> {
    Ok(store::data_dir()?.join("installed.json"))
}

impl Record {
    /// One that cannot be read counts as none: what is installed is noted again.
    fn load() -> Result<Self> {
        let text = read(&record_file()?)?.unwrap_or_default();
        Ok(serde_json::from_str(&text).unwrap_or_default())
    }

    fn save(&self) -> Result<()> {
        write(&record_file()?, &format!("{}\n", serde_json::to_string_pretty(self)?))
    }

    /// One change at a time, also when several programs ask at once.
    fn change<T>(change: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let _lock = lock()?;
        let mut record = Self::load()?;
        let before = record.clone();
        let answer = change(&mut record)?;
        if record != before {
            record.save()?;
        }
        Ok(answer)
    }
}

/// Free again when the file is dropped.
fn lock() -> Result<fs::File> {
    let dir = store::data_dir()?;
    store::private_dir(&dir)?;
    let file = fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("installed.lock"))?;
    file.lock()?;
    Ok(file)
}

fn place(id: &str) -> Result<Option<(PathBuf, &'static str, String)>> {
    let Some((file, key)) = install::server_file(id)? else { return Ok(None) };
    let name = hooks::text(&file)?.to_owned();
    Ok(Some((file, key, name)))
}

fn sha(text: &str) -> Result<String> {
    update::sha256(text.as_bytes())
}

/// Notes an install that the person asked for.
pub(crate) fn note_install(id: &str, exe: &str, with: Option<&str>) -> Result<()> {
    let Some((_, _, key)) = place(id)? else { return Ok(()) };
    let hooks = id.parse().ok().map(|agent| standard(agent, exe)).transpose()?.unwrap_or_default();
    let folder = install::skills_folder(id)?.and_then(|folder| folder.to_str().map(str::to_owned));
    Record::change(|record| {
        let entry = Entry { agent: id.into(), version: VERSION.into(), with: with.map(str::to_owned), hooks, ..Entry::default() };
        record.agents.insert(key, entry);
        if let Some(folder) = folder {
            let written = SKILLS.iter().map(|(name, text)| Ok(((*name).to_owned(), sha(text)?))).collect::<Result<_>>()?;
            record.skills.insert(folder, written);
        }
        Ok(())
    })
}

/// Notes that the person took Memorie out of `id`, so that nothing puts it back.
/// `with` is the agent that brought it, when it goes only because that one does.
pub(crate) fn note_uninstall(id: &str, with: Option<&str>) -> Result<()> {
    let Some((_, _, key)) = place(id)? else { return Ok(()) };
    if !Record::load()?.agents.contains_key(&key) && !crate::installed(id) {
        return Ok(());
    }
    Record::change(|record| {
        record.agents.insert(key, Entry { agent: id.into(), removed: true, with: with.map(str::to_owned), ..Entry::default() });
        Ok(())
    })
}

/// Whether the person took Memorie out of `id` by its name.
pub(crate) fn was_removed(id: &str) -> bool {
    entry(id).is_some_and(|entry| entry.removed && entry.with.is_none())
}

/// Whether `id` was set up only because `other` was.
pub(crate) fn came_with(id: &str, other: &str) -> bool {
    entry(id).is_some_and(|entry| !entry.removed && entry.with.as_deref() == Some(other))
}

fn entry(id: &str) -> Option<Entry> {
    let (_, _, key) = place(id).ok()??;
    Record::load().ok()?.agents.remove(&key)
}

/// Repairs every agent that Memorie was installed in and says what it put back, one line for each agent, and which
/// settings it could not read, which stay as they are. Nothing is written or said when all is well.
pub fn repair() -> Vec<String> {
    let mut said = Vec::new();
    if let Err(error) = repair_all(&mut said) {
        crate::faults::notice("repair", &format!("{error:#}"));
        said.push(format!("Memorie could not repair itself: {error:#}"));
    }
    said
}

/// The settings that cannot be read, so that nothing in them is repaired. Only reads.
pub fn problems() -> Vec<String> {
    let Ok(ready) = Record::load().map(|known| installs(&known)) else { return Vec::new() };
    let mut all = Vec::new();
    for (id, name, file, key, _) in ready {
        all.extend(server(id, &file, key).err().map(|error| problem(name, &error)));
        let hooks = id.parse().ok().map(install::hooks_file);
        all.extend(hooks.and_then(|file| file.and_then(|file| read_json(&file)).err()).map(|error| problem(name, &error)));
    }
    all
}

fn problem(name: &str, error: &anyhow::Error) -> String {
    format!("{name}: {error:#}. Correct that file, and Memorie repairs the rest by itself.")
}

type Install = (&'static str, &'static str, PathBuf, &'static str, String);

/// The agents that Memorie was installed in: id, name, file with the servers, their key and the name in the record.
fn installs(known: &Record) -> Vec<Install> {
    let mut ready = Vec::new();
    for (id, name) in known_names() {
        let Ok(Some((file, key, at))) = place(id) else { continue };
        let is_ours = match known.agents.get(&at) {
            Some(entry) => !entry.removed && !is_newer(&entry.version),
            None => is_from_before(id, &file, key),
        };
        if is_ours {
            ready.push((id, name, file, key, at));
        }
    }
    ready
}

fn repair_all(said: &mut Vec<String>) -> Result<()> {
    let ready = installs(&Record::load()?);
    if ready.is_empty() {
        return Ok(());
    }
    Record::change(|record| {
        let launcher = join::launcher()?;
        if let Some(line) = mend_launcher(&launcher)? {
            said.push(line);
        }
        let exe = hooks::text(&launcher)?;
        let mut folders = BTreeSet::new();
        for (id, name, file, key, at) in &ready {
            let mut entry = record.agents.get(at).cloned().unwrap_or_default();
            if entry.removed {
                continue;
            }
            entry.agent = (*id).to_owned();
            let mut done = Done::default();
            // Each part is apart, so that one that cannot be read does not stop the others.
            let mut look = |part: Result<()>| said.extend(part.err().map(|error| problem(name, &error)));
            look(mend_server(id, file, key, exe, &mut done));
            if let Some(folder) = install::skills_folder(id)?.filter(|folder| folders.insert(folder.clone())) {
                let skills = record.skills.entry(hooks::text(&folder)?.to_owned()).or_default();
                look(mend_skills(&folder, skills, &mut done));
            }
            if let Ok(agent) = id.parse::<Agent>() {
                look(mend_hooks(agent, exe, &mut entry, &mut done).and_then(|is_reset| match agent {
                    Agent::Claude => mend_savings(is_reset, &entry, &mut done),
                    Agent::Codex => Ok(()),
                }));
            }
            entry.version = VERSION.to_owned();
            record.agents.insert(at.clone(), entry);
            said.extend(done.say(name));
        }
        Ok(())
    })
}

/// A newer Memorie wrote it: opening an older copy must not take it back.
fn is_newer(version: &str) -> bool {
    update::version(version) > update::version(VERSION)
}

/// Earlier versions kept no record. Their installs name our launcher, and those with hooks or skills had at least
/// one of them there. A server that the person wrote by hand comes alone, and stays alone.
fn is_from_before(id: &str, file: &Path, key: &str) -> bool {
    let Ok(Found::Ours(command)) = server(id, file, key) else { return false };
    let is_launcher = join::launchers().is_ok_and(|all| all.iter().any(|launcher| Path::new(&command) == launcher));
    let has_hooks = || -> Result<bool> {
        let Ok(agent) = id.parse() else { return Ok(false) };
        Ok(!ours(&read_json(&install::hooks_file(agent)?)?, agent).is_empty())
    };
    let folder = install::skills_folder(id).ok().flatten();
    let has_skill = |folder: &PathBuf| SKILLS.iter().any(|(skill, _)| folder.join(skill).join("SKILL.md").is_file());
    is_launcher && folder.as_ref().is_none_or(|folder| has_skill(folder) || has_hooks().unwrap_or(false))
}

#[derive(Default)]
struct Done {
    back: Vec<&'static str>,
    new: Vec<&'static str>,
}

impl Done {
    fn say(&self, name: &str) -> Option<String> {
        let parts = |what: &str, all: &[&str]| (!all.is_empty()).then(|| format!("{what} {}", all.join(", ")));
        let said: Vec<_> = [parts("put back", &self.back), parts("updated", &self.new)].into_iter().flatten().collect();
        let restart = if name == "Claude Desktop chats" { "Quit Claude and open it again." } else { "Its next chat uses it." };
        (!said.is_empty()).then(|| format!("{name}: {}. {restart}", said.join("; ")))
    }
}

/// The program is there and can run.
fn runs(program: &Path) -> bool {
    fs::canonicalize(program).is_ok_and(|real| join::is_program(&real))
}

fn mend_launcher(launcher: &Path) -> Result<Option<String>> {
    // The one that earlier versions named is only mended when it is there.
    let is_well = |path: &PathBuf| runs(path) || path != launcher && path.symlink_metadata().is_err();
    if join::launchers()?.iter().all(is_well) {
        return Ok(None);
    }
    // The app has another name than the command beside it.
    let exe = env::current_exe()?.with_file_name(join::PROGRAM);
    ensure!(exe.is_file(), "the memorie command is not next to the app");
    join::check_place(&exe)?;
    join::install_launcher(&exe)?;
    Ok(Some("The 'memorie' command that your agents run was missing or broken and works again.".to_owned()))
}

enum Found {
    Nothing,
    Theirs,
    /// The program it runs.
    Ours(String),
}

/// Fails when the settings cannot be read, so that they are left alone.
fn server(id: &str, file: &Path, key: &str) -> Result<Found> {
    let text = read(file)?.unwrap_or_default();
    let found = |command: Option<&str>| match command {
        Some(command) if is_program(command) => Found::Ours(command.to_owned()),
        _ => Found::Theirs,
    };
    let what = || format!("{} was not changed", file.display());
    Ok(match shape(id) {
        Some(Shape::Toml) => {
            let settings = install::valid_toml(&text).with_context(what)?;
            match settings.get(key).and_then(|servers| servers.get("memorie")) {
                Some(entry) => found(entry.get("command").and_then(toml::Value::as_str)),
                None => Found::Nothing,
            }
        }
        Some(Shape::GooseYaml) => match install::goose_entry(&text) {
            Some((start, end, _)) => {
                let command = text[start..end].lines().find_map(|line| line.trim().strip_prefix("cmd:"));
                // It is written as JSON, which YAML accepts.
                let command = command.map(str::trim).map(|text| serde_json::from_str(text).unwrap_or_else(|_| text.trim_matches('\'').to_owned()));
                found(command.as_deref())
            }
            None => Found::Nothing,
        },
        _ => {
            let settings = jsonc::parse(&text).with_context(what)?;
            match settings.get(key).and_then(|servers| servers.get("memorie")) {
                Some(entry) => found(entry["command"].as_str().or_else(|| entry["command"][0].as_str())),
                None => Found::Nothing,
            }
        }
    })
}

fn is_gone(file: &Path) -> Result<bool> {
    Ok(read(file)?.is_none_or(|text| text.trim().is_empty()))
}

fn mend_server(id: &str, file: &Path, key: &str, exe: &str, done: &mut Done) -> Result<()> {
    install::check_place(file)?;
    match server(id, file, key)? {
        Found::Theirs => return Ok(()),
        // A bare name is found in PATH, by the agent and not by us.
        Found::Ours(command) if !Path::new(&command).is_absolute() || runs(Path::new(&command)) => return Ok(()),
        Found::Ours(_) => {}
        Found::Nothing if is_gone(file)? => {
            // Without the agent there is nothing to repair.
            if !clients::clients().iter().any(|client| client.id == id && client.detected) {
                return Ok(());
            }
        }
        Found::Nothing if id == "claude" && program("claude").is_none() => return Ok(()),
        Found::Nothing => {}
    }
    install::add_server(id, file, key, exe)?;
    done.back.push(SERVER);
    Ok(())
}

fn mend_skills(folder: &Path, known: &mut Skills, done: &mut Done) -> Result<()> {
    let (mut has_back, mut has_new) = (false, false);
    for (name, new) in SKILLS {
        let path = folder.join(name).join("SKILL.md");
        install::check_place(&path)?;
        let written = known.get(name);
        match read(&path)? {
            Some(text) if text == new => {}
            // An empty file is a write that was cut short.
            Some(text) if !text.trim().is_empty() || written.is_none() => {
                let is_as_written = match written {
                    Some(written) => sha(&text)? == *written,
                    None => is_our_skill(name, &text),
                };
                if !is_as_written {
                    continue;
                }
                write(&path, new)?;
                has_new = true;
            }
            _ => {
                write(&path, new)?;
                has_back = true;
            }
        }
        known.insert(name.to_owned(), sha(new)?);
    }
    done.back.extend(has_back.then_some(SKILL_SET));
    done.new.extend((has_new && !has_back).then_some(SKILL_SET));
    Ok(())
}

/// What this version writes for each event.
fn standard(agent: Agent, exe: &str) -> Result<BTreeMap<String, Value>> {
    let mut settings = serde_json::json!({});
    hooks::add_hooks(&mut settings, agent, exe)?;
    let events = settings["hooks"].as_object().context("there are no hooks")?;
    Ok(events.iter().map(|(event, groups)| (event.clone(), groups[0].clone())).collect())
}

/// Our own hooks in each event, without the ones that the person has beside them.
fn ours(settings: &Value, agent: Agent) -> BTreeMap<String, Vec<Value>> {
    let mut all = BTreeMap::new();
    for (event, groups) in settings["hooks"].as_object().into_iter().flatten() {
        let groups: Vec<_> = groups.as_array().into_iter().flatten().filter_map(|group| {
            let mut group = group.clone();
            let list = group.get_mut("hooks")?.as_array_mut()?;
            list.retain(|hook| hooks::is_ours(hook, agent));
            (!list.is_empty()).then_some(group)
        }).collect();
        if !groups.is_empty() {
            all.insert(event.clone(), groups);
        }
    }
    all
}

/// The program of one of our hooks is not there any more.
fn is_broken(groups: &[Value], agent: Agent) -> bool {
    let mut commands = groups.iter().flat_map(|group| group["hooks"].as_array().into_iter().flatten()).filter_map(|hook| hook["command"].as_str());
    commands.any(|command| {
        let program = command.rsplit_once(&format!(" hook {agent}")).map_or(command, |(program, _)| program);
        let program = match program.strip_prefix('\'').and_then(|program| program.strip_suffix('\'')) {
            Some(quoted) => quoted.replace(r"'\''", "'"),
            None => program.trim_matches('"').to_owned(),
        };
        let program = Path::new(&program);
        program.is_absolute() && !runs(program)
    })
}

/// Returns whether the whole file was gone.
fn mend_hooks(agent: Agent, exe: &str, entry: &mut Entry, done: &mut Done) -> Result<bool> {
    let path = install::hooks_file(agent)?;
    install::check_place(&path)?;
    let settings = read_json(&path)?;
    let (now, new) = (ours(&settings, agent), standard(agent, exe)?);
    let is_reset = is_gone(&path)?;
    let mut text = read(&path)?.unwrap_or_default();
    let before = text.clone();
    if now.is_empty() {
        // Without Codex or Claude Code there is nothing to repair.
        if is_reset && !path.parent().is_some_and(Path::exists) && !is_here(agent) {
            return Ok(false);
        }
        text = hooks::hooks_text(&path, agent, Some(exe))?.unwrap_or_default();
        done.back.push(HOOKS);
    } else {
        let is_known = !entry.hooks.is_empty();
        let (mut has_back, mut has_new) = (false, false);
        for (event, group) in &new {
            let Some(found) = now.get(event) else {
                text = with_event(&text, agent, event, Some(group))?;
                // One that was never written came with this version.
                let is_new = !entry.hooks.contains_key(event);
                has_new |= is_new;
                has_back |= !is_new;
                continue;
            };
            if found[..] == [group.clone()] {
                continue;
            }
            let is_broken = is_broken(found, agent);
            // One that differs from what was written was edited by the person.
            if is_broken || !is_known || entry.hooks.get(event).is_some_and(|old| found[..] == [old.clone()]) {
                text = with_event(&text, agent, event, Some(group))?;
                has_back |= is_broken;
                has_new |= !is_broken;
            }
        }
        for event in now.keys().filter(|event| !new.contains_key(*event)) {
            text = with_event(&text, agent, event, None)?;
            has_new = true;
        }
        done.back.extend(has_back.then_some(HOOKS));
        done.new.extend((has_new && !has_back).then_some(HOOKS));
    }
    if text != before {
        write(&path, &text)?;
    }
    entry.hooks = new;
    Ok(is_reset)
}

fn is_here(agent: Agent) -> bool {
    clients::clients().iter().any(|client| client.id == agent.as_str() && client.detected)
}

/// `text` with our hook of one event replaced, or taken out, and every other byte as it was when that can be done.
fn with_event(text: &str, agent: Agent, event: &str, group: Option<&Value>) -> Result<String> {
    let settings = jsonc::parse(text)?;
    let mut wanted = settings.clone();
    if ours(&settings, agent).contains_key(event) {
        let mut only = serde_json::json!({"hooks": {event: settings["hooks"][event]}});
        hooks::remove_hooks(&mut only, agent);
        let all = wanted["hooks"].as_object_mut().context("'hooks' is not a JSON object")?;
        match only["hooks"].get(event) {
            Some(rest) => all[event] = rest.clone(),
            None => { all.shift_remove(event); }
        }
    }
    if let Some(group) = group {
        let list = hooks::child(&mut wanted, "hooks")?.entry(event).or_insert_with(|| Value::Array(Vec::new()));
        list.as_array_mut().with_context(|| format!("'hooks.{event}' is not a list"))?.push(group.clone());
    }
    let is_whole = |group: &Value| group["hooks"].as_array().is_some_and(|list| list.iter().all(|hook| hooks::is_ours(hook, agent)));
    let exact = jsonc::remove_hook(text, event, is_whole).and_then(|text| match group {
        Some(group) => jsonc::add_hook(&text, event, group),
        None => Some(text),
    });
    match exact.filter(|text| jsonc::parse(text).is_ok_and(|now| now == wanted)) {
        Some(text) => Ok(text),
        None => hooks::changed(text, &wanted),
    }
}

/// The subagents and the setting for earlier compaction, which keep their own notes of what the person deleted.
fn mend_savings(is_reset: bool, entry: &Entry, done: &mut Done) -> Result<()> {
    let (file, folder) = (install::claude_settings()?, install::helpers_folder()?);
    let has_helpers = helpers::has_any(&folder)?;
    let is_lost = has_helpers && !folder.exists();
    let is_cut = has_helpers && helpers::is_cut_short(&folder)?;
    if !is_reset && !is_lost && !is_cut && entry.version == VERSION {
        return Ok(());
    }
    if savings::is_off(&file, &Savings::default())? {
        return Ok(());
    }
    if is_reset {
        savings::forget_keys(&file)?;
    }
    if is_lost {
        helpers::forget(&folder)?;
    }
    savings::add(&file, &folder, &Savings::default())?;
    done.back.extend((is_lost || is_cut).then_some(HELPERS));
    Ok(())
}
