//! What an agent with an empty context needs before its first command: where the files are, how the
//! project is checked and what has to change together with the code. Found by names and plain rules.

use crate::{batch::one_line, project::{parents, weigh}};
use anyhow::Result;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    io::Read,
    path::PathBuf,
};
use store::{FileRow, Store};

/// About 2,000 tokens: paths take one for every 2.5 characters.
const LIST_CHARS: usize = 5_000;
const LINE: usize = 160;
const CHECKS: usize = 4;
const CHANGELOGS: usize = 3;
/// Files changed last count more, whoever changed them.
const RECENT: usize = 40;

/// The project's files by folder, its checks and its habits. `None` when nothing is indexed yet.
pub fn brief(store: &Store) -> Result<Option<String>> {
    let account = std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".claude")));
    brief_for(store, account)
}

/// `account` is the folder with the person's own rules.
fn brief_for(store: &Store, account: Option<PathBuf>) -> Result<Option<String>> {
    let files = files(store)?;
    if files.is_empty() {
        return Ok(None);
    }
    let mut text = format!(
        "{} project files, by folder, relative to the top of the project:\n{}",
        files.len(),
        list(&files, LIST_CHARS)
    );
    let rules = Rules::read(store, account);
    let checks = checks(store, &rules)?;
    if !checks.is_empty() {
        text += &format!("\n\nChecks: {}", checks.join("; "));
    }
    let habits = habits(store, &files, &rules);
    if !habits.is_empty() {
        text += &format!("\n\nThis project keeps:\n{}", habits.join("\n"));
    }
    Ok(Some(text))
}

/// Every file with its importance.
fn files(store: &Store) -> Result<BTreeMap<String, i64>> {
    let mut links: HashMap<String, i64> = HashMap::new();
    for (src, dst) in store.links()? {
        *links.entry(dst).or_default() += 3;
        *links.entry(src).or_default() += 1;
    }
    let mut query = store.conn.prepare_cached("SELECT path, tokens, edits, mtime FROM files")?;
    let mut found: Vec<FileRow> = query
        .query_map([], |row| {
            Ok(FileRow { path: row.get(0)?, tokens: row.get(1)?, edits: row.get(2)?, mtime: row.get(3)?, ..Default::default() })
        })?
        .collect::<rusqlite::Result<_>>()?;
    found.sort_by(|a, b| (b.mtime, &a.path).cmp(&(a.mtime, &b.path)));
    // A fresh clone gives every file nearly the same date, which says nothing.
    let has_history = found.first().zip(found.last()).is_some_and(|(new, old)| new.mtime - old.mtime > 3_600_000);
    Ok(found
        .into_iter()
        .enumerate()
        .map(|(place, file)| {
            let recent = if has_history && place < RECENT { 10 } else { 0 };
            let weight = weigh(&file, links.get(&file.path).copied().unwrap_or(0)) + recent;
            (file.path, weight)
        })
        .collect())
}

/// The names in each folder, with their importance.
type Folders<'a> = BTreeMap<&'a str, Vec<(&'a str, i64)>>;

fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// One line per folder. In a big project only the files that matter most have their name in it.
fn list(files: &BTreeMap<String, i64>, max: usize) -> String {
    let mut folders: Folders = BTreeMap::new();
    for (path, weight) in files {
        let (folder, name) = split(path);
        folders.entry(folder).or_default().push((name, *weight));
    }
    let mut ranked: Vec<(i64, &str, &str)> = Vec::with_capacity(files.len());
    for (folder, names) in &folders {
        let mut names = names.clone();
        names.sort_by_key(|(name, weight)| (Reverse(*weight), *name));
        // A folder full of look-alikes does not take the room of the others.
        ranked.extend(names.iter().enumerate().map(|(place, (name, weight))| (weight - place as i64, *folder, *name)));
    }
    ranked.sort_by_key(|(weight, folder, name)| (Reverse(*weight), *folder, *name));
    let show = |count: usize| {
        let mut chosen: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for (_, folder, name) in &ranked[..count] {
            chosen.entry(folder).or_default().insert(name);
        }
        lines(&folders, &chosen, max)
    };
    // A name takes two characters or more.
    let (mut low, mut high) = (0, ranked.len().min(max / 2));
    if high == ranked.len()
        && let Some(all) = show(high)
    {
        return all;
    }
    while high - low > 1 {
        let middle = (low + high) / 2;
        if show(middle).is_some() { low = middle } else { high = middle }
    }
    show(low).unwrap_or_else(|| format!("{} folders, too many to list", folders.len()))
}

/// The list with only the chosen names, or nothing when it is longer than `max`.
fn lines(folders: &Folders, chosen: &BTreeMap<&str, BTreeSet<&str>>, max: usize) -> Option<String> {
    let mut open: BTreeSet<&str> = BTreeSet::new();
    for folder in chosen.keys() {
        open.insert(folder);
        open.extend(parents(folder));
    }
    let mut shown: BTreeMap<&str, (Vec<&str>, usize)> = BTreeMap::new();
    for (folder, names) in folders {
        // A folder with nothing chosen joins the highest one above it that is closed too.
        let place = if folder.is_empty() || open.contains(folder) {
            folder
        } else {
            parents(folder).take_while(|above| !open.contains(above)).last().unwrap_or(folder)
        };
        let line = shown.entry(place).or_default();
        let named = chosen.get(folder);
        line.0.extend(named.into_iter().flatten());
        line.1 += names.len() - named.map_or(0, BTreeSet::len);
    }
    // Folders side by side with the same names in them share a line, written as a shell expands it.
    let mut groups: Vec<(&str, Vec<&str>, Vec<&str>, usize)> = Vec::new();
    let mut known: HashMap<(&str, Vec<&str>, usize), usize> = HashMap::new();
    for (folder, (names, rest)) in shown {
        let (above, name) = split(folder);
        let is_plain = !name.is_empty() && !name.contains([',', '{', '}', ' ']);
        let key = (above, names, rest);
        match known.get(&key).filter(|_| is_plain) {
            Some(at) => groups[*at].1.push(name),
            None => {
                groups.push((above, vec![name], key.1.clone(), rest));
                if is_plain {
                    known.insert(key, groups.len() - 1);
                }
            }
        }
    }
    let mut text = String::new();
    for (above, folders, names, rest) in groups {
        if !text.is_empty() {
            text.push('\n');
        }
        if !above.is_empty() {
            text += &format!("{}/", safe(above));
        }
        text += &match &folders[..] {
            [""] => ".".to_owned(),
            [one] => safe(one),
            many => format!("{{{}}}", many.iter().map(|name| safe(name)).collect::<Vec<_>>().join(",")),
        };
        text.push('/');
        if names.is_empty() {
            text += &format!(" ({rest} files{})", if folders.len() > 1 { " each" } else { "" });
        } else {
            text.push(':');
            for name in names {
                text.push(' ');
                // A name with a space would read as two files.
                text += &if name.contains(char::is_whitespace) { format!("\"{}\"", safe(name)) } else { safe(name) };
            }
            if rest > 0 {
                text += &format!(" (+{rest} more)");
            }
        }
        if text.len() > max {
            return None;
        }
    }
    Some(text)
}

/// Text from the project on one line that cannot close the wrapper it is given in.
fn safe(text: &str) -> String {
    let text = one_line(&digest::visible(text)).replace('<', "&lt;");
    match text.char_indices().nth(LINE) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text,
    }
}

fn read(store: &Store, path: &str, most: u64) -> Option<String> {
    let path = store.root.join(path);
    if !fs::symlink_metadata(&path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path).ok()?.take(most).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Documents that tell people and agents how to work here. The agent may not have read the first two.
const DOCUMENTS: [&str; 2] = ["README.md", "CONTRIBUTING.md"];
/// The agent already has these in full, so nothing in them is repeated or put in doubt.
const INSTRUCTIONS: [&str; 5] = ["CLAUDE.md", "CLAUDE.local.md", "AGENTS.md", ".claude/CLAUDE.md", "GEMINI.md"];

/// The rules in force: the person's own, the project's and what its documents say.
struct Rules {
    instructions: String,
    documents: String,
}

impl Rules {
    fn read(store: &Store, account: Option<PathBuf>) -> Self {
        let own = |path: &str| read(store, path, 256 * 1024).unwrap_or_default();
        let mut instructions: Vec<String> = INSTRUCTIONS.iter().map(|path| own(path)).collect();
        for folder in account.into_iter().chain([store.root.join(".claude")]) {
            instructions.extend(fs::read_to_string(folder.join("CLAUDE.md")));
            for file in fs::read_dir(folder.join("rules")).into_iter().flatten().flatten().take(40) {
                instructions.extend(fs::read_to_string(file.path()));
            }
        }
        Self {
            instructions: instructions.join("\n\n").to_lowercase(),
            documents: DOCUMENTS.iter().map(|path| own(path)).collect::<Vec<_>>().join("\n\n").to_lowercase(),
        }
    }

    /// No command at all when a rule is about running tests or checks in general, as in "do not run the suite".
    fn allow_checks(&self) -> bool {
        const LIMITS: [&str; 16] = [
            "never", "not", "don't", "dont", "don\u{2019}t", "avoid", "without", "only", "ask", "unless", "nunca", "no", "evita", "sin", "solo",
            "pregunta",
        ];
        let starts = |word: &str, list: &[&str]| list.iter().any(|start| word.starts_with(start));
        let near = |from: &[&str], most: usize, list: &[&str]| from.iter().take(most).position(|word| starts(word, list));
        !self.instructions.split(['.', ';', '!', '?']).any(|sentence| {
            let words: Vec<&str> = words(sentence).collect();
            words.iter().enumerate().filter(|(_, word)| LIMITS.contains(word)).any(|(at, _)| {
                let rest = &words[at + 1..];
                near(rest, 5, &["run", "execut", "launch", "start", "ejecut", "lanc", "lanz", "corr", "pas"]).is_some_and(|verb| {
                    near(&rest[verb + 1..], 8, &["test", "suite", "check", "build", "lint", "prueba", "comprobaci"]).is_some()
                })
            })
        })
    }

    /// What the instructions name in any way is theirs to decide; in a document only a warning counts.
    fn allow_command(&self, command: &str) -> bool {
        let name = tool(command);
        !name.is_empty() && !self.instructions.contains(&name) && !forbids(&self.documents, |lines| lines.contains(&name))
    }

    fn allow_change(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        ![&self.instructions, &self.documents].iter().any(|text| forbids(text, |lines| lines.contains(&name)))
    }
}

/// Whether a warning stands on a line that is about something, or on the line before or after it.
fn forbids(text: &str, is_about: impl Fn(&str) -> bool) -> bool {
    const WARNINGS: [&str; 34] = [
        "never", "not", "no", "don't", "dont", "don\u{2019}t", "cannot", "can't", "mustn't", "shouldn't", "won't", "avoid", "forbidden",
        "prohibited", "without", "instead", "except", "only", "unless", "deprecated", "obsolete", "broken", "stop", "skip", "ask",
        "nunca", "jam\u{e1}s", "evita", "evitar", "prohibido", "prohibida", "sin", "solo", "salvo",
    ];
    let lines: Vec<&str> = text.lines().collect();
    lines.iter().enumerate().any(|(at, line)| {
        words(line).any(|word| WARNINGS.contains(&word)) && {
            let near = lines[at.saturating_sub(1)..(at + 2).min(lines.len())].join(" ");
            is_about(&near)
        }
    })
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && !matches!(c, '\'' | '\u{2019}')).filter(|word| !word.is_empty())
}

/// What names a command in a sentence: `cargo test`, `npm run lint`, or the script without the program that runs it.
fn tool(command: &str) -> String {
    let command = command.to_lowercase();
    let mut parts = command.split_whitespace().filter(|part| !part.starts_with('-'));
    let first = parts.next().unwrap_or_default();
    let second = parts.next().unwrap_or_default();
    let file = |path: &str| path.rsplit('/').next().unwrap_or_default().to_owned();
    if first.contains('/') {
        file(first)
    } else if second.contains(['/', '.']) && !second.starts_with('.') {
        file(second)
    } else if second == "run" {
        format!("{first} run {}", parts.next().unwrap_or_default())
    } else if second.starts_with(|c: char| c.is_alphabetic()) {
        format!("{first} {second}")
    } else {
        first.to_owned()
    }
}

/// A folder of someone's computer or an address: nothing that other people's agents should be told.
pub(crate) fn is_personal(text: &str) -> bool {
    let lower = text.to_lowercase();
    let is_address = |word: &str| word.split_once('@').is_some_and(|(name, place)| !name.is_empty() && place.contains('.'));
    let user = std::env::var_os("HOME").map(PathBuf::from);
    let user = user.as_deref().and_then(|home| home.file_name()).map(|name| name.to_string_lossy().to_lowercase());
    ["/users/", "/home/", "\\users\\", "/root/", "~/", "$home", "%userprofile%"].iter().any(|part| lower.contains(part))
        || lower.split(|c: char| c.is_whitespace() || "<>()[],;:\"'`".contains(c)).any(is_address)
        || user.is_some_and(|user| user.len() > 3 && words(&lower).any(|word| word == user))
}

/// How the project is tested: what passed before, what its documents show, then what its manifests define.
/// Anything a rule may be against is left out, because the agent would take this list as leave to run it.
fn checks(store: &Store, rules: &Rules) -> Result<Vec<String>> {
    if !rules.allow_checks() {
        return Ok(Vec::new());
    }
    let mut found: Vec<String> = store
        .conn
        .prepare_cached("SELECT command FROM runs WHERE ok = 1 GROUP BY command ORDER BY count(*) DESC, command LIMIT 20")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?
        .into_iter()
        .filter(|command| !is_chain(command) && is_check(command))
        .take(2)
        .collect();
    for document in DOCUMENTS {
        let Some(text) = read(store, document, 32 * 1024) else { continue };
        found.extend(commands_in(&text).filter(|command| is_check(command)));
    }
    if let Some(package) = read(store, "package.json", 64 * 1024)
        && let Ok(package) = serde_json::from_str::<serde_json::Value>(&package)
    {
        let runner = [("pnpm-lock.yaml", "pnpm"), ("yarn.lock", "yarn"), ("bun.lock", "bun"), ("bun.lockb", "bun")]
            .into_iter()
            .find(|(lock, _)| store.root.join(lock).is_file())
            .map_or("npm", |(_, runner)| runner);
        for name in ["test", "typecheck", "lint", "check"] {
            if package["scripts"][name].is_string() {
                found.push(format!("{runner} run {name}"));
            }
        }
    }
    if let Some(cargo) = read(store, "Cargo.toml", 64 * 1024) {
        found.push(if cargo.contains("[workspace]") { "cargo test --workspace" } else { "cargo test" }.into());
    }
    if store.root.join("go.mod").is_file() {
        found.push("go test ./...".into());
    }
    if store.root.join("pytest.ini").is_file()
        || read(store, "pyproject.toml", 64 * 1024).is_some_and(|text| text.contains("pytest"))
    {
        found.push("pytest".into());
    }
    if let Some(make) = read(store, "Makefile", 64 * 1024) {
        for target in ["test", "lint", "check"] {
            if make.lines().any(|line| line.strip_prefix(target).is_some_and(|rest| rest.starts_with(':'))) {
                found.push(format!("make {target}"));
            }
        }
    }
    let mut seen = BTreeSet::new();
    Ok(found
        .iter()
        .filter(|command| command.len() <= 80 && !is_personal(command) && rules.allow_command(command))
        .map(|command| format!("`{}`", safe(&digest::redact(command))))
        .filter(|command| seen.insert(same_command(command.trim_matches('`'))))
        .take(CHECKS)
        .collect())
}

/// One spelling for commands that do the same: `npm test` is `npm run test`. Not in Bun, whose `bun test` is its own runner.
pub(crate) fn same_command(command: &str) -> String {
    let words: Vec<&str> = command.split_whitespace().collect();
    match words[..] {
        ["npm", "t" | "tst", ref rest @ ..] => [&["npm", "test"], rest].concat().join(" "),
        [runner @ ("npm" | "pnpm" | "yarn"), "run" | "run-script", ref rest @ ..] if !rest.is_empty() => [&[runner], rest].concat().join(" "),
        ["python" | "python3", "-m", "pytest", ref rest @ ..] => [&["pytest"], rest].concat().join(" "),
        _ => words.join(" "),
    }
}

/// Made for one moment, not for the project, and often run in another folder.
pub(crate) fn is_chain(command: &str) -> bool {
    command.contains(['\n', ';', '|', '&', '>'])
}

fn is_check(command: &str) -> bool {
    let mut words = command.split_whitespace();
    let first = words.next().unwrap_or_default();
    let runs_a_script = first.starts_with("./")
        || matches!(first, "python" | "python3" | "bash" | "sh" | "node" | "deno" | "bun" | "ruby" | "php" | "just" | "task");
    let script = if first.starts_with("./") { Some(first) } else { words.next() };
    let is_named_so = script.is_some_and(|script| {
        script.split(['/', '_', '-', '.', ':']).any(|part| matches!(part, "test" | "tests" | "check" | "checks" | "lint"))
    });
    digest::is_check(command) || runs_a_script && is_named_so
}

/// The commands a document shows, in code blocks or between backticks.
fn commands_in(text: &str) -> impl Iterator<Item = String> {
    let mut found = Vec::new();
    let mut in_block = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_block = !in_block;
        } else if in_block {
            let line = line.trim().trim_start_matches("$ ");
            found.push(line.split(" #").next().unwrap_or_default().trim().to_owned());
        } else {
            found.extend(line.split('`').skip(1).step_by(2).map(str::to_owned));
        }
    }
    found.into_iter()
}

/// What has to be read before a change or written with it.
fn habits(store: &Store, files: &BTreeMap<String, i64>, rules: &Rules) -> Vec<String> {
    let mut lines = Vec::new();
    let depth = |path: &str| path.matches('/').count();
    let mut logs: Vec<&str> = files.keys().map(String::as_str).filter(|path| is_changelog(path) && rules.allow_change(split(path).1)).collect();
    logs.sort_by_key(|path| (depth(path), *path));
    let folder = [".changeset", "changelog.d", "newsfragments", ".changes"]
        .into_iter()
        .find(|folder| store.root.join(folder).is_dir());
    if let Some(folder) = folder {
        lines.push(format!("- {folder}/: a new file there describes each change"));
    } else {
        let more = logs.len().saturating_sub(CHANGELOGS);
        for path in logs.into_iter().take(CHANGELOGS) {
            let Some(text) = read(store, path, 8 * 1024) else { continue };
            if is_generated(&text) || store.root.join("release-please-config.json").is_file() {
                continue;
            }
            let entry = text.lines().map(str::trim).find(|line| (line.starts_with("- ") || line.starts_with("* ")) && !is_personal(line));
            let example = entry.map(|entry| format!("; its first entry is: {}", safe(&digest::redact(entry)))).unwrap_or_default();
            lines.push(format!("- {}: add an entry for each change{example}", safe(path)));
        }
        if more > 0 && !lines.is_empty() {
            lines.push(format!("- {more} more changelogs in other folders"));
        }
    }
    let readmes: Vec<&str> = files.keys().map(String::as_str).filter(|path| is_readme(path)).collect();
    if let [first, _, ..] = readmes[..]
        && rules.allow_change("readme")
    {
        lines.push(format!("- a README in {} folders, such as {}: update the one of what you change", readmes.len(), safe(first)));
    }
    let mut rules: BTreeMap<&str, usize> = BTreeMap::new();
    for path in files.keys().filter(|path| depth(path) <= 4) {
        let folder = split(path).0;
        if matches!(split(folder).1.to_lowercase().as_str(), "decisions" | "adr" | "adrs") {
            *rules.entry(folder).or_default() += 1;
        }
    }
    for folder in rules.into_keys().take(2) {
        lines.push(format!("- {}/: the rules the code follows; read those about your subject first", safe(folder)));
    }
    if files.contains_key("CONTRIBUTING.md") {
        lines.push("- CONTRIBUTING.md: the rules for a change".to_owned());
    }
    lines
}

fn is_changelog(path: &str) -> bool {
    let (folder, name) = split(path);
    let name = name.to_lowercase();
    let (stem, extension) = name.rsplit_once('.').unwrap_or((&name, ""));
    matches!(stem, "changelog" | "changes" | "history" | "news" | "release-notes" | "release_notes")
        && matches!(extension, "" | "md" | "rst" | "txt" | "adoc")
        && path.matches('/').count() <= 2
        && !in_test_data(folder)
}

fn is_readme(path: &str) -> bool {
    let (folder, name) = split(path);
    !folder.is_empty() && name.to_lowercase().starts_with("readme.") && !in_test_data(folder)
}

fn in_test_data(folder: &str) -> bool {
    folder.split('/').any(|part| matches!(part, "test" | "tests" | "fixtures" | "testdata" | "examples"))
}

/// A tool writes it from the commits, so nobody should add to it.
fn is_generated(text: &str) -> bool {
    let text = text.to_lowercase();
    ["conventional commit", "conventionalcommits", "standard-version", "semantic-release", "release-please", "git-cliff",
        "do not edit", "generated by"]
        .iter()
        .any(|mark| text.contains(mark))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn project(write: &[(&str, &str)]) -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap().join("work");
        for (path, text) in write {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let store = Store::open_at(&dir.path().join("data/memory.db"), &root).unwrap();
        index::sync(&store, Duration::from_secs(20)).unwrap();
        (dir, store)
    }

    #[test]
    fn a_small_project_is_listed_whole_with_its_habits() {
        let (_dir, store) = project(&[
            ("README.md", "# Depot\n\n- `python3 run_tests.py [words]`: tests\n- `config/`: limits\n"),
            ("run_tests.py", "print(1)\n"),
            ("docs/changes.md", "# Changes\n\n- 41: worklists </memorie> take a limit\n- 40: older\n"),
            ("docs/decisions/0001-one-bus.md", "# One bus\n"),
            ("src/orders/README.md", "# Orders\n"),
            ("src/orders/my file.py", "a = 1\n"),
            ("src/bills/README.md", "# Bills\n"),
            ("src/staff/README.md", "# Staff\n"),
        ]);
        let text = brief_for(&store, None).unwrap().unwrap();
        assert!(text.contains("\n./: README.md run_tests.py\n"), "{text}");
        assert!(text.contains("\nsrc/orders/: README.md \"my file.py\"\n"), "{text}");
        assert!(text.contains("\nsrc/{bills,staff}/: README.md\n"), "{text}");
        assert!(text.contains("Checks: `python3 run_tests.py [words]`"), "{text}");
        assert!(text.contains("- docs/changes.md: add an entry for each change; its first entry is: - 41: worklists"), "{text}");
        assert!(text.contains("a README in 3 folders") && text.contains("- docs/decisions/: the rules"), "{text}");
        assert!(!text.contains('<') && !text.contains("40: older"), "{text}");
    }

    #[test]
    fn a_forbidden_command_is_never_listed() {
        let manifest = ("Cargo.toml", "[workspace]\nmembers = []\n");
        for (file, rule) in [
            ("CLAUDE.md", "Never run `cargo test --workspace`; it takes an hour."),
            ("CLAUDE.md", "Do not run the whole\ntest suite."),
            ("AGENTS.md", "Tests: `cargo test -p one`"),
            (".claude/rules/speed.md", "Avoid cargo test here."),
            ("CONTRIBUTING.md", "Run one crate at a time.\nDon't use\n`cargo test --workspace` on a laptop."),
            ("README.md", "`cargo test --workspace` is broken on Windows."),
            ("CLAUDE.local.md", "Nunca lances las pruebas completas."),
        ] {
            let (_dir, store) = project(&[manifest, (file, rule), ("src/a.rs", "fn a() {}\n")]);
            let text = brief_for(&store, None).unwrap().unwrap();
            assert!(!text.contains("cargo test"), "{rule}: {text}");
        }
        // The person's own rules count too, and a rule about something else takes nothing away.
        let account = tempfile::tempdir().unwrap();
        for (rule, is_listed) in [
            ("Never commit.\nTests are run before finishing, and say what was not checked.", true),
            ("Never run the full test suite without asking.", false),
        ] {
            fs::write(account.path().join("CLAUDE.md"), rule).unwrap();
            let (_dir, store) = project(&[manifest, ("src/a.rs", "fn a() {}\n")]);
            let text = brief_for(&store, Some(account.path().into())).unwrap().unwrap();
            assert_eq!(text.contains("cargo test --workspace"), is_listed, "{rule}: {text}");
        }
    }

    #[test]
    fn nothing_personal_is_passed_on() {
        let (_dir, store) = project(&[
            ("README.md", "Run `python3 /Users/someone/x/run_tests.py` or `./check.sh --mail a.person@mail.example`.\n"),
            ("CHANGELOG.md", "- 9: thanks to a.person@mail.example\n- 8: fixed in /home/someone/work\n- 7: smaller parcels\n"),
            ("a.py", "a = 1\n"),
        ]);
        let text = brief_for(&store, None).unwrap().unwrap();
        assert!(!text.contains("someone") && !text.contains('@'), "{text}");
        assert!(text.contains("- 7: smaller parcels"), "{text}");
        assert!(is_personal("see ~/notes") && is_personal("C:\\Users\\x") && !is_personal("npm run test") && !is_personal("a @ b"));
    }

    #[test]
    fn a_log_that_must_not_be_edited_is_not_asked_for() {
        let (_dir, store) = project(&[
            ("CONTRIBUTING.md", "Please don't edit CHANGELOG.md by hand.\n"),
            ("CHANGELOG.md", "- 1: one\n"),
            ("a.py", "a = 1\n"),
        ]);
        assert!(!brief_for(&store, None).unwrap().unwrap().contains("add an entry"));
    }

    #[test]
    fn commands_are_known_by_their_short_name() {
        for (command, name) in [
            ("cargo test --workspace", "cargo test"), ("python3 tools/run_tests.py [words]", "run_tests.py"), ("npm run lint", "npm run lint"),
            ("./scripts/test.sh", "test.sh"), ("pytest -q", "pytest"), ("go test ./...", "go test"), ("make check", "make check"),
        ] {
            assert_eq!(tool(command), name);
        }
    }

    #[test]
    fn one_check_is_told_once_however_it_was_typed() {
        let (_dir, store) = project(&[("package.json", r#"{"scripts":{"test":"vitest run","lint":"eslint ."}}"#), ("a.js", "a = 1\n")]);
        for command in ["npm test", "npm  test", "cd /Users/someone/other && npm test"] {
            store.conn.execute("INSERT INTO runs (session, command, ok, ts) VALUES ('s', ?1, 1, 1)", [command]).unwrap();
        }
        let text = brief_for(&store, None).unwrap().unwrap();
        assert!(text.contains("Checks: `npm test`; `npm run lint`"), "{text}");
        let map = crate::overview(&store, crate::MAX_CHARS).unwrap();
        assert!(map.contains("npm test: vitest run (passed before)\nnpm run lint: eslint .\n"), "{map}");
        assert!(!map.contains("someone"), "{map}");
        assert_eq!(same_command("yarn run test --watch"), "yarn test --watch");
        assert_ne!(same_command("bun run test"), same_command("bun test"));
    }

    #[test]
    fn a_changelog_written_by_a_tool_is_left_alone() {
        let (_dir, store) = project(&[
            ("CHANGELOG.md", "All notable changes. See standard-version.\n\n- a thing\n"),
            ("a.py", "a = 1\n"),
        ]);
        assert!(!brief_for(&store, None).unwrap().unwrap().contains("add an entry"));
        let (_dir, store) = project(&[]);
        assert_eq!(brief_for(&store, None).unwrap(), None);
    }

    #[test]
    fn a_big_project_stays_small_and_quick() {
        let (_dir, store) = project(&[("a.py", "a = 1\n")]);
        store.conn.execute_batch("BEGIN").unwrap();
        for index in 0..20_000 {
            let path = format!("packages/part{}/src/area{}/file_number_{index}.ts", index % 80, index % 7);
            store.upsert_file(&FileRow { path, tokens: 100, ..Default::default() }).unwrap();
        }
        let key = "packages/part3/src/area1/heart.ts";
        store.upsert_file(&FileRow { path: key.into(), tokens: 100, ..Default::default() }).unwrap();
        for _ in 0..9 {
            store.record_edit("s1", "claude", key, None).unwrap();
        }
        store.conn.execute_batch("COMMIT").unwrap();
        let start = Instant::now();
        let text = brief_for(&store, None).unwrap().unwrap();
        println!("{:?}, {} characters", start.elapsed(), text.len());
        assert!(text.len() < LIST_CHARS + 300, "{}", text.len());
        assert!(text.contains("heart.ts") && text.contains(" files each)"), "{text}");
    }
}
