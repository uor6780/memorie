//! The list of projects opened with Memorie, shared by the app and the command line.

use crate::{now, paths, place};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    env, fs,
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

/// Ids of the projects the person asked to forget.
const IGNORED: &str = "ignored.json";

/// The page a project keeps about itself, at its root.
pub const PAGE: &str = "MEMORIE.md";
/// A line of every page that Memorie keeps.
pub const PAGE_MARK: &str = "<!-- memorie:page v1 -->";
/// A line of the page of a project whose map is shared. Until 0.1.6 those were the only pages.
pub const MAP_MARK: &str = "<!-- memorie:shared-map v1 -->";
/// In place of "About" in a page whose project does not say yet what it is.
pub const UNSAID: &str = "Not written yet: two or three sentences on what this project is, who it is for and how it is used.";
/// Where a chat went, when that is not the folder it was opened in: one file for each such chat, with the path.
pub const CHATS: &str = "chats";
const PAGE_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub root: PathBuf,
    pub name: String,
    pub last_opened: i64,
}

/// Opened projects, most recent first.
pub fn list() -> Result<Vec<Project>> {
    let mut projects: Vec<Project> = read_sound("registry.json")?;
    projects.sort_by_key(|project| std::cmp::Reverse(project.last_opened));
    Ok(projects)
}

/// The project a folder belongs to: the nearest one, from this folder up, that has `.git`, or else that has a page
/// of Memorie or is already in the list, also under the path it had before it was moved. Never the home folder or a
/// system one, and a folder for everything, such as Documents, only when the person added it by name.
pub fn project_above(folder: &Path) -> Option<PathBuf> {
    let root = paths::find_root(folder);
    let known = list().unwrap_or_default();
    let is_known = |dir: &Path| known.iter().any(|project| project.root == *dir);
    if root.join(".git").exists() && !paths::is_off_limits(&root) && (!is_wide(&root) || is_known(&root)) {
        return Some(root);
    }
    let folder = fs::canonicalize(folder).ok()?;
    folder
        .ancestors()
        .find(|dir| (is_known(dir) || has_page(dir) && !is_wide(dir)) && !paths::is_off_limits(dir))
        .or_else(|| {
            let is_one_missing = known.iter().any(|project| !project.root.exists());
            folder
                .ancestors()
                .filter(|_| is_one_missing)
                .find(|dir| !paths::is_off_limits(dir) && place::has_memory(dir))
        })
        .map(Path::to_path_buf)
}

/// Whether the folder has a page that Memorie keeps.
pub fn has_page(folder: &Path) -> bool {
    let file = folder.join(PAGE);
    let mut text = Vec::new();
    fs::symlink_metadata(&file).is_ok_and(|found| found.is_file())
        && fs::File::open(&file).is_ok_and(|file| file.take(PAGE_BYTES).read_to_end(&mut text).is_ok())
        && String::from_utf8_lossy(&text).lines().any(|line| [PAGE_MARK, MAP_MARK].contains(&line.trim()))
}

/// Whether a text begins with what stands in for "About", also when an editor broke its line.
pub fn is_unsaid(text: &str) -> bool {
    text.split_whitespace().zip(UNSAID.split_whitespace()).take_while(|(one, other)| one == other).count() >= 6
}

fn homes() -> impl Iterator<Item = PathBuf> {
    ["HOME", "USERPROFILE"]
        .iter()
        .filter_map(|name| env::var_os(name).filter(|home| !home.is_empty()))
        .map(|home| fs::canonicalize(&home).unwrap_or_else(|_| home.into()))
}

fn is_named(folder: &Path, names: &[&str]) -> bool {
    folder.file_name().is_some_and(|name| names.iter().any(|other| name.eq_ignore_ascii_case(other)))
}

/// A folder the system or a disk gives everybody for everything.
fn is_wide(folder: &Path) -> bool {
    const WIDE: &[&str] = &[
        "Desktop", "Documents", "Downloads", "Pictures", "Movies", "Videos", "Music", "Public", "Dropbox", "OneDrive",
        "Google Drive",
    ];
    let Some(above) = folder.parent() else { return true };
    is_named(folder, WIDE) && homes().any(|home| home == above)
        || ["/Volumes", "/mnt", "/media"].iter().any(|place| above == Path::new(place))
}

/// A folder that holds many things and is no project itself: the home folder, Documents, or the one where the
/// person keeps the projects.
pub fn is_general(folder: &Path) -> bool {
    const SHELVES: &[&str] = &[
        "projects", "proyectos", "projets", "projekte", "code", "coding", "dev", "developer", "development", "repos",
        "repositories", "workspace", "workspaces", "sites", "github",
    ];
    if paths::is_off_limits(folder) || is_wide(folder) {
        return true;
    }
    let (mut has_project, mut has_files) = (false, false);
    for item in fs::read_dir(folder).into_iter().flatten().flatten().take(200) {
        let is_hidden = item.file_name().to_string_lossy().starts_with('.');
        match item.file_type() {
            Ok(kind) if kind.is_dir() && !is_hidden => has_project |= item.path().join(".git").exists() || has_page(&item.path()),
            Ok(_) if !is_hidden => has_files = true,
            _ => {}
        }
    }
    let is_shelf = is_named(folder, SHELVES) && folder.parent().is_some_and(is_general);
    if is_shelf { has_project || !has_files } else { has_project && !has_files }
}

/// The project that begins, or goes on, when an agent working in `open` changes the file at `change`: the known one
/// it is in, else the open folder, else the first folder below a general one. `None` when there is none, when it may
/// not have a memory, and when the person asked to forget it.
pub fn place_of(change: &Path, open: &Path) -> Option<PathBuf> {
    let open = fs::canonicalize(open).ok()?;
    let change = paths::existing(&open.join(change));
    let folder = change.parent()?;
    if let Some(known) = folder.ancestors().find(|dir| dir.is_dir()).and_then(project_above) {
        return Some(known);
    }
    let is_inside = folder.starts_with(&open);
    let is_own = |part: &std::ffi::OsStr| [".claude", ".codex", ".memorie", ".git"].iter().any(|own| part == *own);
    let root = if is_inside && !is_general(&open) {
        let below = change.strip_prefix(&open).ok()?;
        (!below.iter().any(is_own)).then_some(open)?
    } else {
        let base = if is_inside { open } else { homes().find(|home| folder.starts_with(home))? };
        let mut dir = base.clone();
        let mut found = None;
        for part in folder.strip_prefix(&base).ok()? {
            let is_programs = homes().any(|home| home == dir) && ["Library", "Applications", "AppData"].iter().any(|name| part == *name);
            if is_programs || part.to_string_lossy().starts_with('.') {
                return None;
            }
            dir.push(part);
            if !is_general(&dir) {
                found = Some(dir);
                break;
            }
        }
        found?
    };
    let is_hidden = root.file_name().is_none_or(|name| name.to_string_lossy().starts_with('.'));
    (!is_hidden && may_begin(&root)).then_some(root)
}

/// Whether nothing forbids a memory for this folder. A folder inside a forgotten project is forgotten too.
pub fn may_begin(folder: &Path) -> bool {
    !paths::is_off_limits(folder) && !paths::is_temporary(folder) && !is_forgotten(folder)
}

pub fn is_forgotten(folder: &Path) -> bool {
    folder.ancestors().any(|dir| is_ignored(dir).unwrap_or(false))
}

/// Whether the person asked to forget the project at `root`.
pub fn is_ignored(root: &Path) -> Result<bool> {
    let ignored: Vec<String> = read_sound(IGNORED)?;
    Ok(!ignored.is_empty()
        && (ignored.contains(&paths::project_id(root))
            || place::earlier_id(root).is_some_and(|id| ignored.contains(&id))))
}

/// Adds a project nobody asked for by name. False when the person asked to forget it.
pub fn add(root: &Path) -> Result<bool> {
    if is_ignored(root)? {
        return Ok(false);
    }
    let project = project_at(root)?;
    if list().is_ok_and(|known| known.iter().any(|other| other.id == project.id)) {
        return Ok(true);
    }
    let mut is_in = true;
    update(|projects, ignored| {
        // It may have been forgotten, or added, while this process waited.
        is_in = !ignored.contains(&project.id);
        if is_in && !projects.iter().any(|other| other.id == project.id) {
            projects.push(project);
        }
    })?;
    Ok(is_in)
}

/// Adds the project or marks it as just opened, also when it was forgotten before.
pub fn touch(root: &Path) -> Result<Project> {
    let project = project_at(root)?;
    update(|projects, ignored| {
        ignored.retain(|id| *id != project.id);
        projects.retain(|other| other.id != project.id);
        projects.push(project.clone());
    })?;
    Ok(project)
}

fn project_at(root: &Path) -> Result<Project> {
    let root = fs::canonicalize(root).with_context(|| format!("cannot open {}", root.display()))?;
    Ok(Project {
        id: paths::project_id(&root),
        name: root.file_name().map_or_else(
            || root.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        ),
        root,
        last_opened: now(),
    })
}

/// Forgets the project and keeps it out until someone adds it by name. Its memory stays on disk.
pub fn remove(id: &str) -> Result<()> {
    update(|projects, ignored| {
        projects.retain(|project| project.id != id);
        if !ignored.iter().any(|other| other == id) {
            ignored.push(id.to_owned());
        }
    })?;
    tidy_chats()
}

/// Deletes what says where a chat went when it is older than a month, and takes out the path of a project that is
/// no longer in the list. The empty file still tells that the chat had a project before.
pub fn tidy_chats() -> Result<()> {
    const MONTH: Duration = Duration::from_secs(30 * 24 * 60 * 60);
    let Ok(files) = fs::read_dir(paths::data_dir()?.join(CHATS)) else { return Ok(()) };
    let known = list()?;
    for file in files.flatten().map(|file| file.path()) {
        let age = fs::metadata(&file).and_then(|found| found.modified()).ok().and_then(|at| at.elapsed().ok());
        if age.is_some_and(|age| age > MONTH) {
            fs::remove_file(&file).with_context(|| format!("cannot delete {}", file.display()))?;
        } else if fs::read_to_string(&file).is_ok_and(|root| !root.is_empty() && !known.iter().any(|project| project.root == *root)) {
            fs::write(&file, "").with_context(|| format!("cannot empty {}", file.display()))?;
        }
    }
    Ok(())
}

fn read<T: DeserializeOwned>(file: &Path) -> Result<Vec<T>> {
    match fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .with_context(|| format!("{} is damaged", file.display())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error).with_context(|| format!("cannot read {}", file.display())),
    }
}

/// Reads a list; a damaged one is repaired first, so it cannot keep every project out.
fn read_sound<T: DeserializeOwned>(name: &str) -> Result<Vec<T>> {
    let file = paths::data_dir()?.join(name);
    match read(&file) {
        Err(error) if error.is::<serde_json::Error>() => {
            update(|_, _| {})?;
            read(&file)
        }
        list => list,
    }
}

pub(crate) fn update(change: impl FnOnce(&mut Vec<Project>, &mut Vec<String>)) -> Result<()> {
    let dir = paths::data_dir()?;
    paths::private_dir(&dir)?;
    let lock = paths::private_file(
        fs::OpenOptions::new().create(true).truncate(false).write(true),
        &dir.join("registry.lock"),
    )?;
    lock.lock().context("cannot lock the project list")?;

    let file = dir.join("registry.json");
    let mut projects = match read(&file) {
        Ok(projects) => projects,
        // The memories themselves are safe, so a damaged list is set aside and started again.
        Err(error) if error.is::<serde_json::Error>() => {
            fs::rename(&file, dir.join("registry.damaged.json"))
                .context("cannot set the damaged project list aside")?;
            place::known(&dir).into_iter().filter_map(|root| project_at(&root).ok()).collect()
        }
        Err(error) => return Err(error),
    };
    let mut ignored: Vec<String> = match read(&dir.join(IGNORED)) {
        Err(error) if error.is::<serde_json::Error>() => {
            fs::rename(dir.join(IGNORED), dir.join("ignored.damaged.json"))
                .context("cannot set the damaged list of forgotten projects aside")?;
            Vec::new()
        }
        ignored => ignored?,
    };
    let before = ignored.clone();
    change(&mut projects, &mut ignored);
    // Saved first, so a forgotten project is never in neither list.
    if ignored != before {
        save(&dir, IGNORED, &ignored)?;
    }
    save(&dir, "registry.json", &projects)
}

fn save(dir: &Path, name: &str, list: &impl Serialize) -> Result<()> {
    let draft = dir.join(format!("{name}.tmp"));
    let mut out = paths::private_file(
        fs::OpenOptions::new().create(true).truncate(true).write(true),
        &draft,
    )?;
    out.write_all(&serde_json::to_vec_pretty(list)?)?;
    out.sync_all()?;
    fs::rename(&draft, dir.join(name)).context("cannot save the project list")
}
