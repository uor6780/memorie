//! What agents read: compact text, most important first, never above the size asked for.

use crate::{
    Gap,
    batch::{one_line, restore_search},
    brief::{is_chain, is_personal, same_command},
    project::{Project, parents},
};
use anyhow::{Result, bail};
use std::{cmp::Reverse, collections::{BTreeMap, HashMap, HashSet}, fs, io::Read, path::Path};
use store::{Flow, Note, Purpose, Store};

const LINE: usize = 240;
/// Files nobody described shown per folder, so that one folder of look-alikes does not fill the map.
const SIBLINGS: usize = 4;
/// Below this, a file with no description is not a key file.
const KEY_WEIGHT: i64 = 12;
const SUBFOLDERS: usize = 16;
/// Tokens of a file that is read in no time.
const SMALL: i64 = 150;
/// In a project with no more files than this, each one matters.
const FEW: usize = 24;
/// With more flows than this, the overview names their files without saying what each step does.
const DETAILED_FLOWS: usize = 5;
/// Settings are rarely imported, so their links do not show how much depends on them.
const SETTINGS_WEIGHT: i64 = 10;
const PLAIN_FILES: usize = 24;
/// Room kept for the line that says how much was left out.
const REST: usize = 28;
/// A line cut shorter than this says nothing.
const MIN_LINE: usize = 60;

struct Section {
    title: String,
    lines: Vec<String>,
    /// Parts of the space this section may take before the others have had theirs.
    share: usize,
}

impl Section {
    fn new(title: &str, share: usize, lines: Vec<String>) -> Self {
        Self { title: title.to_owned(), lines, share }
    }
}

/// The whole project at a glance.
pub fn overview(store: &Store, max_chars: usize) -> Result<String> {
    // Another process may be writing; reading must work all the same.
    let _ = restore_search(store);
    let project = Project::load(store)?;
    let name = store.root.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let mut head = format!("PROJECT {name}");
    if let Some(purpose) = project.purposes.get("project") {
        head += &format!("\n{}", said(purpose));
    }
    let tokens: i64 = project.files.values().map(|file| file.tokens).sum();
    head += &format!("\n{} files, about {} tokens", project.files.len(), short(tokens));

    let mut folders: Vec<(&String, bool, i64, usize)> = project
        .folders
        .iter()
        .map(|(path, folder)| {
            (path, project.is_described("folder", path), folder.weight, folder.files)
        })
        .collect();
    folders.sort_by_key(|(path, described, weight, _)| {
        (Reverse(*described), path.matches('/').count(), Reverse(*weight), path.as_str())
    });
    let folders = folders
        .into_iter()
        .filter(|(path, ..)| project.purpose("folder", path).is_some() || !path.contains('/'))
        .map(|(path, _, _, files)| match project.purpose("folder", path) {
            Some(purpose) => format!("{path}/: {}", said(purpose)),
            None => format!("{path}/ ({files} files){}", inside(&project, path)),
        })
        .collect();

    let files = key_files(&project);
    let flows = store.flows()?;
    let gaps = gaps(&project);
    let old = gaps.iter().filter(|gap| gap.may_be_old).map(|gap| gap.subject.trim_start_matches("file:").to_owned()).collect();
    let mut per_folder: HashMap<&str, usize> = HashMap::new();
    let missing = gaps
        .iter()
        .filter(|gap| !gap.may_be_old)
        .filter(|gap| {
            let siblings = per_folder.entry(parents(&gap.subject).next().unwrap_or_default()).or_default();
            *siblings += 1;
            *siblings <= SIBLINGS
        })
        .take(10)
        .map(gap_line)
        .collect::<Vec<_>>();
    let missing = if missing.is_empty() { Vec::new() } else { vec![missing.join(", ")] };
    let flow_text = if flows.len() <= DETAILED_FLOWS { flow_with_steps } else { flow_line };
    let sections = vec![
        Section::new("RUN AND CHECK", 8, commands(store)?),
        Section::new("FOLDERS (~ words of its own files)", 20, folders),
        Section::new("KEY FILES (~ first words of the file, not a description)", 30, files),
        Section::new("FLOWS", 14, flows.iter().map(|flow| flow_text(&project, flow)).collect()),
        Section::new("DECISIONS", 16, notes_of(store, "decision")?),
        Section::new("OPEN ERRORS", 8, errors(store, &project, |_| true)?),
        Section::new("KNOWN DEAD ENDS", 5, notes_of(store, "failed_attempt")?),
        Section::new("TO DO", 4, notes_of(store, "todo")?),
        Section::new("MISSING (not described yet)", 9, missing),
        Section::new("MAY BE OLD (changed since described)", 5, old),
    ];
    let foot = "DEEPER: open the files named above that fit your task; map of a folder/, file or flow name says more; search for the rest.";
    Ok(fit(&head, sections, foot, max_chars))
}

/// Names of the subfolders nobody described, for a folder with nothing better to say.
fn inside(project: &Project, path: &str) -> String {
    let prefix = format!("{path}/");
    let names: Vec<&str> = project
        .folders
        .keys()
        .filter_map(|other| other.strip_prefix(&prefix))
        .filter(|name| !name.contains('/') && project.purpose("folder", &format!("{prefix}{name}")).is_none())
        .collect();
    match names.len() {
        0 => String::new(),
        count if count > SUBFOLDERS => format!(": {}, +{} more", names[..SUBFOLDERS].join(", "), count - SUBFOLDERS),
        _ => format!(": {}", names.join(", ")),
    }
}

/// Every described file, then the most important of the others that say what they are.
fn key_files(project: &Project) -> Vec<String> {
    let mut per_folder: HashMap<&str, usize> = HashMap::new();
    // The words of a main module are already those of its folder.
    let mut seen: HashSet<String> = project.purposes.values().filter(|own| own.automatic && own.subject.starts_with("folder:")).map(said).collect();
    let mut lines = Vec::new();
    let mut plain = 0;
    for file in project.ranked(true) {
        let Some(text) = file_text(project, &file.path) else { continue };
        if !project.is_described("file", &file.path) {
            let siblings = per_folder.entry(parents(&file.path).next().unwrap_or_default()).or_default();
            let important = plain < 6 || project.weights[&file.path] >= KEY_WEIGHT;
            if plain >= PLAIN_FILES || *siblings >= SIBLINGS || !important || !seen.insert(text.clone()) {
                continue;
            }
            *siblings += 1;
            plain += 1;
        }
        lines.push(format!("{}: {text}", file.path));
    }
    lines
}

/// One folder, file or flow in depth.
pub fn zoom(store: &Store, target: &str, max_chars: usize) -> Result<String> {
    let target = target.trim();
    let target = target
        .strip_prefix("file:")
        .or_else(|| target.strip_prefix("folder:"))
        .or_else(|| target.strip_prefix("flow:"))
        .unwrap_or(target)
        .trim();
    if matches!(target, "" | "." | "./" | "/" | "project") {
        return overview(store, max_chars);
    }
    let project = Project::load(store)?;
    let flows = store.flows()?;
    if let Some(flow) = flows.iter().find(|flow| flow.name.to_lowercase() == target.to_lowercase()) {
        return Ok(zoom_flow(&project, flow, max_chars));
    }
    let path = store.rel_path(Path::new(target)).and_then(|path| project.spelling(&path));
    match path {
        Some(path) if project.files.contains_key(&path) => zoom_file(store, &project, &flows, &path, max_chars),
        Some(path) => zoom_folder(store, &project, &flows, &path, max_chars),
        None => {
            let mut close: Vec<String> = project.closest(target).into_iter().map(str::to_owned).collect();
            let wanted = target.to_lowercase();
            close.extend(
                flows.iter().filter(|flow| flow.name.to_lowercase().contains(&wanted)).take(3).map(|flow| flow.name.clone()),
            );
            let shown: String = target.chars().take(120).collect();
            match close.is_empty() {
                true => bail!("'{shown}' is not in the map; ask for the map without a target or search for it"),
                false => bail!("'{shown}' is not in the map; closest: {}", close.join(", ")),
            }
        }
    }
}

fn zoom_flow(project: &Project, flow: &Flow, max: usize) -> String {
    let mut head = format!("FLOW {}", clean(&flow.name));
    if let Some(why) = &flow.why {
        head += &format!("\nwhy: {}", clean(why));
    }
    let steps = flow
        .steps
        .iter()
        .enumerate()
        .map(|(index, step)| {
            format!("{}. {}: {}", index + 1, place(project, &step.path), clean(&step.does))
        })
        .collect();
    let mut seen: Vec<&str> = Vec::new();
    for step in &flow.steps {
        if !seen.contains(&step.path.as_str()) {
            seen.push(&step.path);
        }
    }
    let files = seen
        .into_iter()
        .filter_map(|path| Some(format!("{path}: {}", file_text(project, path)?)))
        .collect();
    fit(&head, vec![Section::new("STEPS", 70, steps), Section::new("FILES", 30, files)], "", max)
}

fn zoom_file(store: &Store, project: &Project, flows: &[Flow], path: &str, max: usize) -> Result<String> {
    let file = &project.files[path];
    let mut head = format!("FILE {path}");
    if let Some(text) = file_text(project, path) {
        head += &format!("\n{text}");
    }
    head += &format!("\nabout {} tokens, {} edits by agents", short(file.tokens), file.edits);
    if let Some(folder) = parents(path).find_map(|folder| project.purpose("folder", folder)) {
        head += &format!("\nin {}/: {}", &folder.subject["folder:".len()..], said(folder));
    }
    let relations = store.relations()?;
    let linked = |out: bool| -> Vec<String> {
        let mut lines: BTreeMap<&str, String> = BTreeMap::new();
        for (src, dst) in &project.links {
            let (own, other) = if out { (src, dst) } else { (dst, src) };
            if own == path {
                lines.insert(other, other.clone());
            }
        }
        let mut described: Vec<String> = Vec::new();
        for link in &relations {
            let (own, other) = if out { (&link.src, &link.dst) } else { (&link.dst, &link.src) };
            if own == path {
                lines.remove(other.as_str());
                described.push(format!("{other} [{}] {}", link.kind, clean(&link.why)));
            }
        }
        let mut plain: Vec<(&str, String)> = lines.into_iter().collect();
        plain.sort_by_key(|(other, _)| (Reverse(project.weights.get(*other).copied().unwrap_or(0)), *other));
        described.extend(plain.into_iter().map(|(other, line)| match file_text(project, other) {
            Some(text) => format!("{line}: {text}"),
            None => line,
        }));
        described
    };
    let outline = store
        .conn
        .prepare_cached(
            "SELECT line_start, title FROM chunks WHERE kind = 'file' AND ref = ?1 AND line_start IS NOT NULL
             ORDER BY line_start",
        )?
        .query_map([path], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    // A part with no name of its own is called like the file.
    let name = path.rsplit('/').next().unwrap_or(path);
    let outline = outline
        .into_iter()
        .filter(|(_, title)| !title.trim().is_empty() && title != path && title != name)
        .map(|(line, title)| format!("{line}: {}", clean(&title)))
        .collect();
    let sections = vec![
        Section::new("USES", 20, linked(true)),
        Section::new("USED BY", 20, linked(false)),
        Section::new("FLOWS", 10, flows_through(project, flows, |step| step == path)),
        Section::new("NOTES", 20, store.notes_for_path(path)?.iter().filter(|note| note.status != "superseded").map(note_line).collect()),
        Section::new("OPEN ERRORS", 10, errors(store, project, |error| error == path)?),
        Section::new("OUTLINE (line: part)", 20, outline),
    ];
    Ok(fit(&head, sections, "", max))
}

fn zoom_folder(store: &Store, project: &Project, flows: &[Flow], path: &str, max: usize) -> Result<String> {
    let folder = &project.folders[path];
    let prefix = format!("{path}/");
    let inside = |other: &str| other == path || other.starts_with(&prefix);
    let mut head = format!("FOLDER {path}/");
    if let Some(purpose) = project.purpose("folder", path) {
        head += &format!("\n{}", said(purpose));
    }
    head += &format!("\n{} files", folder.files);
    let mut folders: Vec<_> = project
        .folders
        .iter()
        .filter(|(other, _)| other.strip_prefix(&prefix).is_some_and(|rest| !rest.contains('/')))
        .collect();
    folders.sort_by_key(|(other, folder)| (Reverse(folder.weight), other.as_str()));
    let folders = folders
        .into_iter()
        .map(|(other, folder)| match project.purpose("folder", other) {
            Some(purpose) => format!("{other}/: {}", said(purpose)),
            None => format!("{other}/ ({} files)", folder.files),
        })
        .collect();
    let files = project
        .ranked(true)
        .into_iter()
        .filter(|file| inside(&file.path))
        .map(|file| match file_text(project, &file.path) {
            Some(text) => format!("{}: {text}", file.path),
            None => file.path.clone(),
        })
        .collect();
    let mut links: Vec<String> = store
        .relations()?
        .iter()
        .filter(|link| inside(&link.src) != inside(&link.dst) || link.src == path || link.dst == path)
        .map(|link| format!("{} -> {} [{}] {}", link.src, link.dst, link.kind, clean(&link.why)))
        .collect();
    let mut outside: BTreeMap<(bool, &str), usize> = BTreeMap::new();
    for (src, dst) in &project.links {
        let (from, to) = (inside(src), inside(dst));
        if from != to {
            let other = if from { dst } else { src };
            let other = parents(other).next().unwrap_or(other);
            *outside.entry((from, other)).or_default() += 1;
        }
    }
    let mut outside: Vec<_> = outside.into_iter().collect();
    outside.sort_by_key(|((from, other), count)| (Reverse(*count), Reverse(*from), *other));
    links.extend(outside.into_iter().map(|((from, other), count)| {
        format!("{} {other} ({count} link{})", if from { "uses" } else { "used by" }, if count == 1 { "" } else { "s" })
    }));
    let notes = store
        .notes(Some("current"))?
        .iter()
        .filter(|note| note.files.iter().any(|file| inside(&file.path)))
        .map(note_line)
        .collect();
    let sections = vec![
        Section::new("FOLDERS (~ words of its own files)", 15, folders),
        Section::new("FILES (~ first words of the file, not a description)", 45, files),
        Section::new("CONNECTIONS", 15, links),
        Section::new("FLOWS", 10, flows_through(project, flows, inside)),
        Section::new("NOTES", 15, notes),
        Section::new("OPEN ERRORS", 5, errors(store, project, inside)?),
    ];
    Ok(fit(&head, sections, "", max))
}

/// The most important gaps first: what neither an agent nor its own files explain, and what may be old.
pub fn todo(store: &Store, limit: usize) -> Result<Vec<Gap>> {
    let mut gaps = gaps(&Project::load(store)?);
    gaps.truncate(limit);
    Ok(gaps)
}

fn gaps(project: &Project) -> Vec<Gap> {
    if project.files.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(i64, Gap)> = Vec::new();
    let mut add = |weight: i64, subject: String, purpose: Option<&Purpose>, reason: String| {
        let may_be_old = purpose.is_some_and(|purpose| purpose.may_be_old);
        if purpose.is_none() || may_be_old {
            found.push((weight, Gap { subject, reason, may_be_old }));
        }
    };
    add(i64::MAX, "project".into(), project.purposes.get("project"), "what the project is".into());
    for (path, folder) in project.folders.iter().filter(|(_, folder)| folder.files > 1) {
        // `src` holds the code of the folder above, and both are explained together.
        if path.strip_suffix("/src").is_some_and(|above| project.purpose("folder", above).is_some()) && project.purpose("folder", path).is_none() {
            continue;
        }
        // One that only holds other folders is explained once most of them are.
        let prefix = format!("{path}/");
        let below = |other: &str| other.strip_prefix(&prefix).is_some_and(|rest| !rest.contains('/'));
        let children: Vec<&String> = project.folders.range(prefix.clone()..).map(|(other, _)| other).take_while(|other| other.starts_with(&prefix)).filter(|other| below(other)).collect();
        let known = children.iter().filter(|child| project.purpose("folder", child).is_some()).count();
        let holds_files = project.files.range(prefix.clone()..).map(|(file, _)| file).take_while(|file| file.starts_with(&prefix)).any(|file| below(file));
        if project.purpose("folder", path).is_none() && !holds_files && !children.is_empty() && known * 2 >= children.len() {
            continue;
        }
        let weight = (folder.weight / 4).min(60) / (1 + path.matches('/').count() as i64);
        add(weight, format!("folder:{path}"), project.purpose("folder", path), format!("{} files", folder.files));
    }
    let mut linked: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, dst) in &project.links {
        *linked.entry(dst).or_default() += 1;
    }
    for (path, file) in &project.files {
        let mut why = Vec::new();
        if let Some(count) = linked.get(path.as_str()) {
            why.push(format!("used by {count}"));
        }
        if file.edits > 0 {
            why.push(format!("{} edits", file.edits));
        }
        let settings = path.contains('/') && [".toml", ".yaml", ".yml", ".ini"].iter().any(|end| path.ends_with(end));
        if project.purpose("file", path).is_none() && !matters(project, path, linked.contains_key(path.as_str())) {
            continue;
        }
        let weight = project.weights[path] + if settings { SETTINGS_WEIGHT } else { 0 };
        add(weight, format!("file:{path}"), project.purpose("file", path), why.join(", "));
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.subject.cmp(&b.1.subject)));
    found.into_iter().map(|(_, gap)| gap).collect()
}

/// Whether a file nobody described is worth an agent's words. Everybody knows what a manifest or a licence
/// is, and data and small files that nothing uses are read in less than it takes to describe them.
fn matters(project: &Project, path: &str, is_used: bool) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let stem = name.split('.').next().unwrap_or_default();
    let is_known = matches!(
        name.as_str(),
        "cargo.toml" | "package.json" | "pyproject.toml" | "composer.json" | "go.mod" | "tsconfig.json" | "requirements.txt" | "__init__.py"
    ) || matches!(stem, "license" | "licence" | "copying" | "notice" | "changelog" | "memorie" | "readme" | "agents" | "claude");
    // The name of a test and what it tests say what it is for.
    let is_test = path.split('/').any(|part| matches!(part.split('.').next(), Some("test" | "tests" | "__tests__" | "fixtures" | "snapshots")))
        || stem.starts_with("test_")
        || stem.ends_with("_test")
        || stem.ends_with("_tests")
        || [".test.", ".spec."].iter().any(|mark| name.contains(mark));
    let file = &project.files[path];
    !is_known && !is_test && file.size > 0 && (is_used || file.edits > 0 || file.tokens >= SMALL || project.files.len() <= FEW)
}

fn gap_line(gap: &Gap) -> String {
    let subject = match gap.subject.strip_prefix("folder:") {
        Some(folder) => format!("{folder}/"),
        None => gap.subject.trim_start_matches("file:").to_owned(),
    };
    if gap.reason.is_empty() { subject } else { format!("{subject} ({})", gap.reason) }
}

fn file_text(project: &Project, path: &str) -> Option<String> {
    let purpose = project.purpose("file", path)?;
    Some(said(purpose) + if purpose.may_be_old { " [may be old]" } else { "" })
}

/// A description, or after `~` the words of the file itself, which nobody gave as one.
fn said(purpose: &Purpose) -> String {
    let text = clean(&purpose.purpose);
    if purpose.automatic { format!("~ {text}") } else { text }
}

/// The described folders nearest the root, with what each is for, for a page that people read. Which ones
/// and their order do not depend on small changes, so the page stays the same while its content does.
pub fn outline(store: &Store, max: usize) -> Result<Vec<(String, String)>> {
    let project = Project::load(store)?;
    let mut folders: Vec<(&String, usize, &Purpose)> =
        project.folders.iter().filter_map(|(path, folder)| Some((path, folder.files, project.purpose("folder", path)?))).collect();
    folders.sort_by_key(|(path, files, purpose)| {
        (path.matches('/').count(), purpose.automatic, Reverse(usize::BITS - files.leading_zeros()), *path)
    });
    folders.truncate(max);
    folders.sort_by_key(|(path, ..)| *path);
    // Escaped whole: the page keeps its own marks in comments.
    Ok(folders.into_iter().map(|(path, _, purpose)| (path.clone(), clean(&purpose.purpose).replace('<', "&lt;"))).collect())
}

/// A path in a flow, which may have been deleted or moved since somebody wrote it.
fn place(project: &Project, path: &str) -> String {
    let exists = project.files.contains_key(path) || project.folders.contains_key(path);
    format!("{path}{}", if exists { "" } else { " [no longer exists]" })
}

fn flow_line(project: &Project, flow: &Flow) -> String {
    let mut steps: Vec<String> = flow.steps.iter().map(|step| place(project, &step.path)).collect();
    steps.dedup();
    format!("{}: {}", clean(&flow.name), steps.join(" -> "))
}

fn flow_with_steps(project: &Project, flow: &Flow) -> String {
    let steps: Vec<String> =
        flow.steps.iter().map(|step| format!("{} ({})", place(project, &step.path), clean(&step.does))).collect();
    format!("{}: {}", clean(&flow.name), steps.join(" -> "))
}

fn flows_through(project: &Project, flows: &[Flow], passes: impl Fn(&str) -> bool) -> Vec<String> {
    flows.iter().filter(|flow| flow.steps.iter().any(|step| passes(&step.path))).map(|flow| flow_line(project, flow)).collect()
}

fn notes_of(store: &Store, kind: &str) -> Result<Vec<String>> {
    let mut notes: Vec<Note> =
        store.notes(Some("current"))?.into_iter().filter(|note| note.kind == kind).collect();
    notes.sort_by_key(|note| (Reverse(note.verified), Reverse(note.id)));
    Ok(notes.iter().map(note_line).collect())
}

fn note_line(note: &Note) -> String {
    let kind = if note.kind == "decision" { String::new() } else { format!(" {}", note.kind.replace('_', " ")) };
    let old = if note.status == "stale" { " [may be old]" } else { "" };
    let why = note.why.as_deref().map(|why| format!(" (why: {})", clean(why))).unwrap_or_default();
    format!("note:{}{kind}{old}: {}{why}", note.id, clean(&note.text))
}

/// Open errors about files that are here: a command run in another folder leaves some about files that are not.
fn errors(store: &Store, project: &Project, concerns: impl Fn(&str) -> bool) -> Result<Vec<String>> {
    Ok(store
        .open_errors()?
        .iter()
        .filter(|error| concerns(error.path.as_deref().unwrap_or_default()))
        .filter(|error| error.path.as_deref().is_none_or(|path| project.files.contains_key(path) || store.root.join(path).exists()))
        .map(|error| {
            let place = match (&error.path, error.line) {
                (Some(path), Some(line)) => format!("{path}:{line}: "),
                (Some(path), None) => format!("{path}: "),
                _ => String::new(),
            };
            // The map can be written to a file of the project, where nobody's folders should be.
            let from = match is_personal(&error.command) {
                true => String::new(),
                false => format!(" (from: {})", clean(&error.command)),
            };
            format!("error:{}: {place}{}{from}", error.id, clean(&error.message))
        })
        .collect())
}

/// Checks that passed here come first, then what the project's own files declare.
fn commands(store: &Store) -> Result<Vec<String>> {
    let ran: Vec<String> = store
        .conn
        .prepare_cached(
            "SELECT command FROM runs WHERE ok = 1 GROUP BY command ORDER BY count(*) DESC, command LIMIT 20",
        )?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut lines: Vec<String> = ran
        .iter()
        .filter(|command| digest::is_check(command) && command.chars().count() <= 120 && !is_chain(command) && !is_personal(command))
        .take(3)
        .map(|command| format!("{} (passed before)", clean(&digest::redact(command))))
        .collect();
    let read = |name: &str| -> Option<String> {
        let path = store.root.join(name);
        if !fs::symlink_metadata(&path).ok()?.is_file() {
            return None;
        }
        let mut text = String::new();
        fs::File::open(path).ok()?.take(64 * 1024).read_to_string(&mut text).ok()?;
        Some(text)
    };
    if let Some(package) = read("package.json").and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        && let Some(scripts) = package["scripts"].as_object()
    {
        let runner = ["pnpm-lock.yaml:pnpm", "yarn.lock:yarn", "bun.lock:bun", "bun.lockb:bun"]
            .iter()
            .filter_map(|pair| pair.split_once(':'))
            .find(|(lock, _)| store.root.join(lock).is_file())
            .map_or("npm", |(_, runner)| runner);
        for name in ["dev", "start", "build", "test", "lint", "typecheck", "check"] {
            if let Some(script) = scripts.get(name).and_then(|script| script.as_str()) {
                lines.push(format!("{runner} run {name}: {}", clean(&digest::redact(script))));
            }
        }
    }
    if let Some(cargo) = read("Cargo.toml") {
        lines.push(if cargo.contains("[workspace]") { "cargo test --workspace".into() } else { "cargo test".into() });
    }
    if read("go.mod").is_some() {
        lines.push("go test ./...".into());
    }
    if read("pyproject.toml").is_some_and(|text| text.contains("pytest")) || read("pytest.ini").is_some() {
        lines.push("pytest".into());
    }
    if let Some(make) = read("Makefile") {
        let targets: Vec<&str> = ["run", "dev", "build", "test", "lint", "check"]
            .into_iter()
            .filter(|target| make.lines().any(|line| line.strip_prefix(target).is_some_and(|rest| rest.starts_with(':'))))
            .collect();
        if !targets.is_empty() {
            lines.push(format!("make {}", targets.join(" | ")));
        }
    }
    // One line for each command, however it was typed, with what its script does.
    const PASSED: &str = " (passed before)";
    let mut known: HashMap<String, usize> = HashMap::new();
    let mut merged: Vec<String> = Vec::new();
    for line in lines {
        let (command, script) = match line.strip_suffix(PASSED) {
            Some(command) => (command, None),
            None => line.split_once(": ").map_or((line.as_str(), None), |(command, script)| (command, Some(script))),
        };
        let key = same_command(command);
        match known.get(&key) {
            Some(&at) => {
                if let (Some(script), Some(command)) = (script, merged[at].strip_suffix(PASSED)) {
                    merged[at] = format!("{command}: {script}{PASSED}");
                }
            }
            None => {
                known.insert(key, merged.len());
                merged.push(line);
            }
        }
    }
    Ok(merged)
}

/// One line that cannot close the wrapper it is given in.
fn clean(text: &str) -> String {
    let text = one_line(text).replace("</", "&lt;/").replace("<memorie", "&lt;memorie");
    match text.chars().count() > LINE {
        true => text.chars().take(LINE - 3).collect::<String>() + "...",
        false => text,
    }
}

fn short(tokens: i64) -> String {
    if tokens >= 1000 { format!("{}k", (tokens + 500) / 1000) } else { tokens.to_string() }
}

/// Gives each section its share, then hands what is left to the first ones that need it.
fn fit(head: &str, sections: Vec<Section>, foot: &str, max: usize) -> String {
    let length = |text: &str| text.chars().count() + 1;
    let sections: Vec<Section> = sections.into_iter().filter(|section| !section.lines.is_empty()).collect();
    let fixed: usize = length(head)
        + length(foot)
        + sections.iter().map(|section| length(&section.title) + 1 + REST).sum::<usize>();
    let space = max.saturating_sub(fixed);
    let shares: usize = sections.iter().map(|section| section.share).sum::<usize>().max(1);
    let mut sections = sections;
    // A first line too long for its section is cut, so that no section is only a title and a number.
    for section in &mut sections {
        let own = (space * section.share / shares).saturating_sub(1);
        let first = &mut section.lines[0];
        if first.chars().count() > own && own >= MIN_LINE {
            *first = first.chars().take(own - 3).chain("...".chars()).collect();
        }
    }
    let mut taken = vec![0; sections.len()];
    let mut left = space;
    for section_limit in [true, false] {
        for (index, section) in sections.iter().enumerate() {
            let mut own = if section_limit { space * section.share / shares } else { left };
            while let Some(line) = section.lines.get(taken[index]) {
                let cost = length(line);
                if cost > own.min(left) {
                    break;
                }
                own -= cost;
                left -= cost;
                taken[index] += 1;
            }
        }
    }
    let mut text = head.to_owned();
    for (section, taken) in sections.iter().zip(taken) {
        if taken == 0 && fixed > max {
            continue;
        }
        text += &format!("\n\n{}", section.title);
        for line in &section.lines[..taken] {
            text += &format!("\n{line}");
        }
        if taken < section.lines.len() {
            text += &format!("\n+{} more", section.lines.len() - taken);
        }
    }
    if !foot.is_empty() {
        text += &format!("\n\n{foot}");
    }
    if text.chars().count() > max {
        text = text.chars().take(max.saturating_sub(3)).chain("...".chars()).take(max).collect();
    }
    text
}
