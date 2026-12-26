//! What `install claude` changes so that every call reads less and nothing stops being available:
//! a light subagent that Claude may choose and an earlier compaction of chats and subagents. On request, MCP servers that the main session never used
//! are left to a subagent.

use crate::{
    connect::{changed, read, read_json, write},
    helpers::{self, FULL, LIGHT, MAIN, WORKER},
    jsonc, launch,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Map, Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

// All documented in code.claude.com/docs/en/settings-reference.
const WINDOW: &str = "autoCompactWindow";
const AGENT: &str = "agent";
/// Written until 0.1.2, so that skills were listed by name alone. Claude chooses a skill by its description, so
/// an update takes back what Memorie wrote in them.
const BUDGET: &str = "skillListingBudgetFraction";
const SKILLS: &str = "skillOverrides";
/// Claude Code accepts no smaller window.
const LEAST: u64 = 100_000;
/// The largest start and the window for it. Compaction begins about 33,000 tokens below the window, and one near the
/// end of a chat is a loss. Chosen by replaying 30 days of real chats and subagents with what was really read again
/// after a compaction: these save tokens, and chats and subagents together cost no more by price than leaving it to
/// Claude Code (which compacts near 367,000 tokens). Smaller windows cost more. Above the last start nothing is set.
/// It also reaches every type of subagent, and one that its own file compacts earlier stays so.
const WINDOWS: [(u64, u64); 2] = [(85_000, 260_000), (140_000, 300_000)];
/// The chats of these days tell how big the start is.
const RECENT_DAYS: u64 = 14;
/// What to do besides connecting the memory. Only Claude Code has them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Savings {
    /// Nothing said keeps what the person chose before, and is yes the first time. A yes also brings back
    /// the ones they deleted.
    pub on: Option<bool>,
    /// The main session leaves the MCP servers it never used to the `memorie-full` agent.
    pub main: bool,
    /// Compact near this many tokens.
    pub window: Option<u64>,
}

impl Savings {
    pub(crate) fn check(&self) -> Result<()> {
        ensure!(self.window.is_none_or(|size| size >= LEAST), "Claude Code accepts {LEAST} tokens or more");
        ensure!(self.on != Some(false) || !self.main && self.window.is_none(), "--no-savings does not go with other savings");
        Ok(())
    }
}

fn window_for(start: Option<u64>) -> Option<u64> {
    let start = start?;
    WINDOWS.iter().find(|(most, _)| start <= *most).map(|(_, window)| *window)
}

/// What Memorie wrote and where, so that only that is undone.
fn mark() -> Result<PathBuf> {
    Ok(store::data_dir()?.join("savings.json"))
}

/// The notes, by settings file: a person may use several folders for Claude Code.
fn written(file: &Path) -> Result<Value> {
    let place = file.to_str().context("the path is not valid text")?;
    if let Some(known) = read_json(&mark()?)?.get(place) {
        return Ok(known.clone());
    }
    // An earlier version had only the window, in a file of its own.
    let old = read_json(&old_mark()?)?;
    Ok(if old["file"] == place && old["window"].is_u64() {
        json!({"keys": {WINDOW: old["window"]}, "chosen": old["window"] != OLD_USUAL})
    } else {
        json!({})
    })
}

/// What that version wrote when the person gave no number.
const OLD_USUAL: u64 = 200_000;

fn old_mark() -> Result<PathBuf> {
    Ok(store::data_dir()?.join("lean.json"))
}

/// When the savings were first added, in seconds since 1970: `memorie usage` counts from there.
fn since(known: &Value) -> Result<u64> {
    if let Some(since) = known["since"].as_u64() {
        return Ok(since);
    }
    // Earlier versions did not note it, but wrote the notes then.
    let noted = fs::metadata(mark()?).and_then(|about| about.modified()).ok().filter(|_| known.get("keys").is_some());
    Ok(noted.unwrap_or_else(SystemTime::now).duration_since(UNIX_EPOCH)?.as_secs())
}

/// Notes what is written now in `file`, or forgets it.
fn note(file: &Path, new: Option<Value>) -> Result<()> {
    let place = file.to_str().context("the path is not valid text")?;
    let mut all = read_json(&mark()?)?;
    let notes = all.as_object_mut().context("Memorie's own note about the settings is not valid")?;
    notes.shift_remove(place);
    notes.extend(new.map(|new| (place.to_owned(), new)));
    if !notes.is_empty() {
        write(&mark()?, &format!("{all:#}\n"))?;
    } else if mark()?.exists() {
        fs::remove_file(mark()?).context("cannot remove Memorie's own note about the settings")?;
    }
    if read_json(&old_mark()?)?["file"] == place {
        fs::remove_file(old_mark()?)?;
    }
    Ok(())
}

/// Where the person already chose, outside the setting itself.
fn elsewhere(settings: &Value, key: &str) -> Option<String> {
    let variable = match key {
        WINDOW => "CLAUDE_CODE_AUTO_COMPACT_WINDOW",
        _ => return None,
    };
    if settings["env"].get(variable).is_some() {
        return Some(format!("env.{variable}"));
    }
    let models = settings["modelSettings"].as_object().filter(|_| key == WINDOW)?;
    let (name, _) = models.iter().find(|(_, model)| model.get(WINDOW).is_some())?;
    Some(format!("modelSettings.{name}.{WINDOW}"))
}

/// `text` with one member changed and every other byte as it was.
fn with(text: &str, key: &str, value: Option<Value>) -> Result<String> {
    let mut settings = jsonc::parse(text)?;
    let fields = settings.as_object_mut().context("the settings are not a JSON object")?;
    if fields.get(key) == value.as_ref() {
        return Ok(text.to_owned());
    }
    // Removed first: a value changed in place would lay the whole file out again.
    let mut text = text.to_owned();
    if fields.shift_remove(key).is_some() {
        text = changed(&text, &settings)?;
    }
    if let Some(value) = value {
        settings[key] = value;
        text = changed(&text, &settings)?;
    }
    Ok(text)
}

/// Whether the person asked for none, now or in an earlier install.
pub(crate) fn is_off(file: &Path, savings: &Savings) -> Result<bool> {
    Ok(match savings.on {
        Some(on) => !on,
        None => written(file)?["off"] == true,
    })
}

/// The settings file is gone, so the person deleted none of its settings one by one.
pub(crate) fn forget_keys(file: &Path) -> Result<()> {
    let mut known = written(file)?;
    if known.get("keys").is_some() {
        known["keys"] = json!({});
        note(file, Some(known))?;
    }
    Ok(())
}

/// Takes them out and remembers it, so that an update does not bring them back.
pub(crate) fn turn_off(home: &Path, file: &Path, folder: Option<&Path>) -> Result<()> {
    let since = since(&written(file)?)?;
    take_out(home, file, folder)?;
    note(file, Some(json!({"off": true, "since": since})))
}

/// What Memorie wrote before and is not there any more: the person deleted it, so it does not come back.
fn unwanted(known: &Value, settings: &Value, folder: &Path) -> Result<Vec<String>> {
    let mut all: Vec<_> = known["unwanted"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
    let keys = known["keys"].as_object().into_iter().flatten().map(|(key, _)| key);
    all.extend(keys.filter(|key| settings.get(key).is_none()).cloned());
    all.extend(helpers::deleted(folder)?);
    // Notes of an earlier version also name what Memorie does not write any more.
    all.retain(|name| [WINDOW, AGENT, WORKER, LIGHT, MAIN, FULL].contains(&name.as_str()));
    all.sort();
    all.dedup();
    Ok(all)
}

/// Adds the savings to the account and returns what the person should know.
pub(crate) fn add(file: &Path, folder: &Path, savings: &Savings) -> Result<Vec<String>> {
    let known = written(file)?;
    let settings = read_json(file)?;
    let ours = |key: &str| known["keys"].get(key).filter(|value| settings.get(key) == Some(*value));
    let mut notes = Vec::new();
    let mut unwanted = if savings.on == Some(true) { Vec::new() } else { unwanted(&known, &settings, folder)? };
    if savings.window.is_some() {
        unwanted.retain(|name| name != WINDOW);
    }
    if savings.main {
        unwanted.retain(|name| ![AGENT, MAIN, FULL].contains(&name.as_str()));
    }
    let is_unwanted = |name: &str| unwanted.iter().any(|unwanted| unwanted == name);
    if !unwanted.is_empty() {
        notes.push("What you deleted of these stays out. 'memorie install claude --savings' brings it back.".to_owned());
    }

    // Asked for once, it stays through updates, with the servers that are unused by then.
    let main = (savings.main || known["main"] == true) && ![AGENT, MAIN, FULL].into_iter().any(is_unwanted);
    let mut servers = Vec::new();
    if main && settings.get(AGENT).is_some() && ours(AGENT).is_none() {
        notes.push(format!("Your settings already choose the main session's agent ({AGENT}), so that was not changed."));
    } else if main {
        servers = folder.parent().map(prefix::unused_servers).unwrap_or_default();
        if servers.is_empty() {
            notes.push("Your recent chats show no large MCP server without use, so the main session keeps them all.".to_owned());
        }
    }
    let agents = helpers::add(folder, &servers, &unwanted)?;
    notes.extend(agents.notes);

    // The person's own number stays through updates; Memorie's follows their latest chats.
    let chosen = savings.window.map(Value::from).or_else(|| ours(WINDOW).filter(|_| known["chosen"] == true).cloned());
    let start = if chosen.is_some() { None } else { folder.parent().and_then(|base| meter::usual_start(base, RECENT_DAYS)) };
    let is_chosen = chosen.is_some();
    let mut wanted = Vec::from_iter(chosen.or_else(|| window_for(start).map(Value::from)).map(|window| (WINDOW, window)));
    if agents.main {
        wanted.push((AGENT, MAIN.into()));
    }

    wanted.retain(|(key, _)| !is_unwanted(key));

    let mut text = read(file)?.unwrap_or_default();
    let mut keys = Map::new();
    for key in [WINDOW, AGENT] {
        let value = wanted.iter().find(|(name, _)| *name == key).map(|(_, value)| value.clone());
        let place = settings.get(key).filter(|_| ours(key).is_none()).map(|_| key.to_owned());
        match (place.or_else(|| elsewhere(&settings, key)), value) {
            (Some(place), value) => {
                if value.is_some() {
                    notes.push(format!("Your settings already choose when to compact ({place}), so that was not changed."));
                }
                if ours(key).is_some() {
                    text = with(&text, key, None)?;
                }
            }
            (None, value) => {
                text = with(&text, key, value.clone())?;
                keys.extend(value.map(|value| (key.to_owned(), value)));
            }
        }
    }
    let listed = text.clone();
    if ours(BUDGET).is_some() {
        text = with(&text, BUDGET, None)?;
    }
    text = without_skills(text, &settings, &known)?;
    if text != listed {
        notes.push("Claude sees again what each skill is for. An earlier version of Memorie listed only their names.".to_owned());
    }
    let new = launch::without_hook(&text).unwrap_or(text);

    // Told first, so that a stop in between leaves nothing unknown behind.
    note(file, Some(json!({
        "keys": keys, "chosen": is_chosen, "start": start, "unwanted": unwanted,
        "main": main, "left out": servers.len(), "since": since(&known)?,
    })))?;
    write(file, &new)?;
    Ok(notes)
}

/// `text` without the skills that an earlier version left with their name alone. One in any other state is the person's.
fn without_skills(mut text: String, settings: &Value, known: &Value) -> Result<String> {
    let mut left = settings[SKILLS].as_object().cloned().unwrap_or_default();
    let ours: Vec<_> = known["skills"]["names"].as_array().into_iter().flatten().filter_map(Value::as_str)
        .filter(|name| left.get(*name).is_some_and(|state| state == "name-only")).map(str::to_owned).collect();
    for name in &ours {
        left.shift_remove(name);
    }
    if left.is_empty() && known["skills"]["made"] == true {
        return with(&text, SKILLS, None);
    }
    for name in ours.iter().rev() {
        text = jsonc::unset(&text, SKILLS, name)?;
    }
    Ok(text)
}

/// Undoes `add`. What the person changed since is theirs.
pub(crate) fn take_out(home: &Path, file: &Path, folder: Option<&Path>) -> Result<()> {
    // Settings that cannot be read stop everything before the first change.
    read_json(file)?;
    if let Some(folder) = folder {
        helpers::take_out(home, folder)?;
    }
    let known = written(file)?;
    if known == json!({}) {
        return Ok(());
    }
    if let Some(mut text) = read(file)? {
        let settings = read_json(file)?;
        for (key, value) in known["keys"].as_object().into_iter().flatten() {
            if settings.get(key) == Some(value) {
                text = with(&text, key, None)?;
            }
        }
        text = without_skills(text, &settings, &known)?;
        text = launch::without_hook(&text).unwrap_or(text);
        write(file, &text)?;
    }
    note(file, None)
}

/// What is working now, in words.
pub(crate) fn active(file: &Path, folder: &Path) -> Result<Vec<String>> {
    let (known, settings) = (written(file)?, read_json(file)?);
    let is_set = |key: &str| known["keys"].get(key).is_some_and(|value| settings.get(key) == Some(value));
    let agents = helpers::active(folder)?;
    let has = |name: &str| agents.iter().any(|agent| agent == name);
    let mut all = Vec::new();
    if known["off"] == true {
        return Ok(vec!["off, as you chose".to_owned()]);
    }
    if has(LIGHT) {
        all.push(format!("a light subagent that Claude can choose ('{LIGHT}')"));
    }
    if has(WORKER) {
        all.push("subagents compacted near 200,000 tokens".to_owned());
    }
    if is_set(WINDOW) {
        let why = match (known["chosen"] == true, known["start"].as_u64()) {
            (true, _) => "the size you chose".to_owned(),
            (_, Some(start)) => format!("yours start at about {start}"),
            _ => "set by an earlier version".to_owned(),
        };
        all.push(format!("chats compacted before {} tokens ({why})", settings[WINDOW]));
    }
    if is_set(AGENT) && has(MAIN) {
        all.push(format!(
            "main session without {} connectors you have not used there, which the '{FULL}' agent has",
            known["left out"]
        ));
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::window_for;

    #[test]
    fn the_window_leaves_room_after_the_start() {
        for (start, window) in [
            (None, None), (Some(15_000), Some(260_000)), (Some(85_000), Some(260_000)), (Some(85_001), Some(300_000)),
            (Some(140_000), Some(300_000)), (Some(140_001), None), (Some(200_000), None),
        ] {
            assert_eq!(window_for(start), window, "{start:?}");
        }
    }
}
