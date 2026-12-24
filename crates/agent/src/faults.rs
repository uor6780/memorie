//! An optional list of Memorie's own faults, in one file that every chat of this account adds to.
//! It is off until the person chooses the file, and nothing in it ever leaves the computer.

use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::{ErrorKind, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

/// Holds the path of the list.
const SWITCH: &str = "faults.path";
const MAX_TEXT: usize = 600;
const OPEN: &str = "- [ ] ";
const HEADER: &str = "# Memorie faults\n\nThe only list, shared by every chat. Add one with `memorie faults \"what \
                      failed\"`, never in a copy. Change `[ ]` to `[x]` when it is fixed.\n\n";

fn switch() -> Result<PathBuf> {
    Ok(store::data_dir()?.join(SWITCH))
}

/// The list, when the person turned it on.
pub fn file() -> Option<PathBuf> {
    let path = PathBuf::from(fs::read_to_string(switch().ok()?).ok()?.trim());
    path.is_absolute().then_some(path)
}

/// Keeps the list in `path` from now on. What the file already has stays.
pub fn turn_on(path: &Path) -> Result<PathBuf> {
    let path = std::path::absolute(path)?;
    let text = path.to_str().context("the path is not valid text")?;
    ensure!(!text.contains('\n') && !path.is_dir(), "{} cannot be the list", path.display());
    change(&path, |_| None)?;
    let switch = switch()?;
    fs::create_dir_all(switch.parent().context("no data folder")?)?;
    fs::write(switch, format!("{text}\n"))?;
    Ok(path)
}

/// Stops keeping it. The file stays.
pub fn turn_off() -> Result<()> {
    match fs::remove_file(switch()?) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

/// Adds a fault once. False when the list already has it open.
pub fn add(text: &str) -> Result<bool> {
    let path = file().context("the list of faults is off; turn it on with 'memorie faults --to <file>'")?;
    let text = digest::clean(text).split_whitespace().collect::<Vec<_>>().join(" ");
    ensure!(!text.is_empty(), "say what failed");
    let text: String = text.chars().take(MAX_TEXT).collect();
    let mut is_new = false;
    change(&path, |old| {
        let known = |line: &str| line.trim().strip_prefix(OPEN).is_some_and(|open| key(open) == key(&text));
        is_new = !old.lines().any(known);
        is_new.then(|| format!("{OPEN}{text}\n"))
    })?;
    Ok(is_new)
}

/// Notes a failure of Memorie itself. It must never disturb the agent, so it says nothing.
pub fn notice(place: &str, what: &str) {
    if file().is_some() {
        let _ = add(&format!("{place}: {what}"));
    }
}

/// Numbers such as sizes, ids and times do not make another fault.
fn key(text: &str) -> String {
    text.to_lowercase().chars().filter(|letter| letter.is_alphabetic()).collect()
}

/// Reads the list and adds to its end under a lock, so chats that write at once lose nothing.
fn change(path: &Path, added: impl FnOnce(&str) -> Option<String>) -> Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut file = fs::OpenOptions::new().create(true).truncate(false).read(true).write(true).open(path)
        .with_context(|| format!("cannot open {}", path.display()))?;
    file.lock()?;
    let mut old = String::new();
    file.read_to_string(&mut old)?;
    let mut new = String::new();
    if old.trim().is_empty() {
        new += HEADER;
    } else if !old.ends_with('\n') {
        new.push('\n');
    }
    new += &added(&old).unwrap_or_default();
    if new.trim().is_empty() {
        return Ok(());
    }
    file.seek(SeekFrom::End(0))?;
    file.write_all(new.as_bytes())?;
    Ok(())
}
