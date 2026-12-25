//! The settings change: small insertions in the text, so every other byte stays as it was.
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::ops::Range;
use std::path::{Path, PathBuf};

#[derive(Default, Debug)]
pub struct Change {
    pub plugins: Vec<String>,
    pub skills: Vec<String>,
    pub servers: Vec<String>,
    /// Servers the app adds by itself: their tools are hidden by a deny rule.
    pub tools: Vec<String>,
}

impl Change {
    pub fn is_empty(&self) -> bool {
        self.plugins.is_empty()
            && self.skills.is_empty()
            && self.servers.is_empty()
            && self.tools.is_empty()
    }
}

/// The end of the JSON value that starts at `at`. The text is already known to be valid.
fn value_end(text: &[u8], at: usize) -> usize {
    let (mut depth, mut quoted, mut i) = (0usize, false, at);
    while i < text.len() {
        let c = text[i];
        if quoted {
            match c {
                b'\\' => i += 1,
                b'"' => {
                    quoted = false;
                    if depth == 0 {
                        return i + 1;
                    }
                }
                _ => {}
            }
        } else {
            match c {
                b'"' => quoted = true,
                b'{' | b'[' => depth += 1,
                b'}' | b']' if depth == 0 => return i,
                b'}' | b']' => {
                    depth -= 1;
                    if depth == 0 {
                        return i + 1;
                    }
                }
                b',' if depth == 0 => return i,
                c if c.is_ascii_whitespace() && depth == 0 => return i,
                _ => {}
            }
        }
        i += 1;
    }
    i
}

/// The value of `key` in the object that opens at `open`.
fn member(text: &str, open: usize, key: &str) -> Option<Range<usize>> {
    let bytes = text.as_bytes();
    let skip = |mut i: usize| {
        while matches!(bytes.get(i), Some(b' ' | b'\n' | b'\r' | b'\t' | b',' | b':')) {
            i += 1;
        }
        i
    };
    let mut at = skip(open + 1);
    let mut found = None;
    while bytes.get(at) == Some(&b'"') {
        let name_end = value_end(bytes, at);
        let start = skip(name_end);
        let end = value_end(bytes, start);
        let name: String = serde_json::from_str(&text[at..name_end]).ok()?;
        // With a repeated key the last one counts.
        if name == key {
            found = Some(start..end);
        }
        at = skip(end);
    }
    found
}

/// Puts `lines` first inside the container that opens at `open`.
fn insert(text: &mut String, open: usize, lines: &[String], indent: &str) {
    if lines.is_empty() {
        return;
    }
    let rest = &text[open + 1..];
    let empty = rest.trim_start().starts_with(['}', ']']);
    let mut added = format!("\n{indent}{}", lines.join(&format!(",\n{indent}")));
    if empty {
        let gap = rest.len() - rest.trim_start().len();
        added.push('\n');
        added.push_str(&indent[..indent.len() - 2]);
        text.replace_range(open + 1..open + 1 + gap, &added);
    } else {
        added.push(',');
        if !rest.starts_with(['\n', '\r']) {
            added.push(' ');
        }
        text.insert_str(open + 1, &added);
    }
}

/// The container under `key` of the object that opens at `root`, created empty when missing.
fn container(
    text: &mut String,
    root: usize,
    key: &str,
    (open, close): (char, char),
    indent: &str,
) -> Result<usize> {
    if member(text, root, key).is_none() {
        insert(text, root, &[format!("\"{key}\": {open}{close}")], indent);
    }
    let at = member(text, root, key).context("could not place the setting")?.start;
    if !text[at..].starts_with(open) {
        bail!("`{key}` in settings.json has an unexpected type; nothing was changed");
    }
    Ok(at)
}

/// The new text of settings.json.
pub fn edit(before: &str, change: &Change) -> Result<String> {
    let mut text = if before.trim().is_empty() { "{}\n".to_owned() } else { before.to_owned() };
    let mut expected: Value = serde_json::from_str(&text)
        .context("settings.json is not valid JSON; nothing was changed")?;
    let quoted = |s: &str| Value::from(s).to_string();
    let root = text.find('{').context("settings.json is not an object")?;
    let maps =
        [("enabledPlugins", &change.plugins, Value::from(false)),
            ("skillOverrides", &change.skills, Value::from("user-invocable-only"))];
    for (key, names, value) in maps {
        if names.is_empty() {
            continue;
        }
        let at = container(&mut text, root, key, ('{', '}'), "  ")?;
        let mut lines = Vec::new();
        for name in names {
            expected[key][name] = value.clone();
            match member(&text, at, name) {
                Some(old) => text.replace_range(old, &value.to_string()),
                None => lines.push(format!("{}: {value}", quoted(name))),
            }
        }
        insert(&mut text, at, &lines, "    ");
    }
    if !change.servers.is_empty() {
        let key = "deniedMcpServers";
        let at = container(&mut text, root, key, ('[', ']'), "  ")?;
        let lines: Vec<String> =
            change.servers.iter().map(|n| format!("{{ \"serverName\": {} }}", quoted(n))).collect();
        insert(&mut text, at, &lines, "    ");
        let mut list: Vec<Value> =
            lines.iter().map(|l| serde_json::from_str(l)).collect::<Result<_, _>>()?;
        list.extend(expected[key].as_array().cloned().unwrap_or_default());
        expected[key] = Value::from(list);
    }
    if !change.tools.is_empty() {
        let outer = container(&mut text, root, "permissions", ('{', '}'), "  ")?;
        let at = container(&mut text, outer, "deny", ('[', ']'), "    ")?;
        let rules: Vec<String> = change.tools.iter().map(|n| format!("mcp__{n}__*")).collect();
        let lines: Vec<String> = rules.iter().map(|r| quoted(r)).collect();
        insert(&mut text, at, &lines, "      ");
        let mut list: Vec<Value> = rules.into_iter().map(Value::from).collect();
        list.extend(expected["permissions"]["deny"].as_array().cloned().unwrap_or_default());
        expected["permissions"]["deny"] = Value::from(list);
    }
    // The text edit must mean exactly the intended change, or it is not used.
    if serde_json::from_str::<Value>(&text)? != expected {
        bail!("the edit of settings.json did not check out; nothing was changed");
    }
    Ok(text)
}

/// A unified diff with every changed line and one line of context.
pub fn diff(before: &str, after: &str) -> String {
    let (old, new): (Vec<&str>, Vec<&str>) = (before.lines().collect(), after.lines().collect());
    // Longest common subsequence; settings files are short.
    let mut best = vec![vec![0u32; new.len() + 1]; old.len() + 1];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            best[i][j] = if old[i] == new[j] {
                best[i + 1][j + 1] + 1
            } else {
                best[i + 1][j].max(best[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut lines: Vec<(char, usize, usize, &str)> = Vec::new();
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && old[i] == new[j] {
            lines.push((' ', i, j, old[i]));
            i += 1;
            j += 1;
        } else if i < old.len() && (j == new.len() || best[i + 1][j] >= best[i][j + 1]) {
            lines.push(('-', i, j, old[i]));
            i += 1;
        } else {
            lines.push(('+', i, j, new[j]));
            j += 1;
        }
    }
    let near = |n: usize| {
        (n.saturating_sub(1)..=(n + 1).min(lines.len() - 1)).any(|k| lines[k].0 != ' ')
    };
    let mut out = String::from("--- ~/.claude/settings.json\n+++ ~/.claude/settings.json\n");
    let mut n = 0;
    while n < lines.len() {
        if !near(n) {
            n += 1;
            continue;
        }
        let end = (n..lines.len()).find(|k| !near(*k)).unwrap_or(lines.len());
        let hunk = &lines[n..end];
        let count = |skip: char| hunk.iter().filter(|l| l.0 != skip).count();
        let first = |at: usize, len: usize| if len == 0 { at } else { at + 1 };
        let (a, b) = (count('+'), count('-'));
        let (from, to) = (first(hunk[0].1, a), first(hunk[0].2, b));
        out.push_str(&format!("@@ -{from},{a} +{to},{b} @@\n"));
        for (sign, _, _, line) in hunk {
            out.push_str(&format!("{sign}{line}\n"));
        }
        n = end;
    }
    out
}

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    // Follow a linked settings file instead of replacing the link.
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let dir = path.parent().context("no folder for the file")?;
    std::fs::create_dir_all(dir)?;
    let temp = dir.join(format!(".memorie-{}.tmp", std::process::id()));
    std::fs::write(&temp, bytes)?;
    if let Ok(meta) = std::fs::metadata(&path) {
        std::fs::set_permissions(&temp, meta.permissions())?;
    }
    std::fs::rename(&temp, &path).with_context(|| format!("could not write {}", path.display()))
}

pub struct Store {
    pub settings: PathBuf,
    /// Where the backup lives.
    pub dir: PathBuf,
}

impl Store {
    pub fn read(&self) -> Result<Option<String>> {
        match std::fs::read(&self.settings) {
            Ok(bytes) => Ok(Some(String::from_utf8(bytes).context("settings.json is not UTF-8")?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).context("could not read settings.json"),
        }
    }

    pub fn apply(&self, change: &Change) -> Result<()> {
        if self.dir.join("after.json").exists() {
            bail!("a change is already applied; run `memorie prefix --undo` first");
        }
        let before = self.read()?;
        let after = edit(before.as_deref().unwrap_or_default(), change)?;
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&self.dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&self.dir, std::fs::Permissions::from_mode(0o700))?;
        }
        let backup = self.dir.join("before.json");
        match &before {
            Some(text) => write(&backup, text.as_bytes())?,
            None if backup.exists() => std::fs::remove_file(&backup)?,
            None => {}
        }
        write(&self.dir.join("after.json"), after.as_bytes())?;
        if let Err(error) = write(&self.settings, after.as_bytes()) {
            let _ = std::fs::remove_file(self.dir.join("after.json"));
            return Err(error);
        }
        Ok(())
    }

    pub fn undo(&self) -> Result<()> {
        let marker = self.dir.join("after.json");
        let Ok(after) = std::fs::read(&marker) else { bail!("nothing to undo") };
        let backup = self.dir.join("before.json");
        if std::fs::read(&self.settings).ok().as_deref() != Some(&after[..]) {
            bail!(
                "settings.json changed after --apply, so it was left alone; the original is in {}",
                backup.display()
            );
        }
        match std::fs::read(&backup) {
            Ok(bytes) => write(&self.settings, &bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::remove_file(&self.settings)?;
            }
            Err(e) => return Err(e).context("could not read the backup"),
        }
        std::fs::remove_file(&marker)?;
        Ok(())
    }
}
