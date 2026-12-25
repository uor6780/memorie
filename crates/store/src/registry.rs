//! The list of projects opened with Memorie, shared by the app and the command line.

use crate::{now, paths, place};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

/// Ids of the projects the person asked to forget.
const IGNORED: &str = "ignored.json";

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

/// The project a folder belongs to: the nearest one, from this folder up, that has `.git` or is
/// already in the list, also under the path it had before it was moved. Never the home folder or a system one.
pub fn project_above(folder: &Path) -> Option<PathBuf> {
    let root = paths::find_root(folder);
    if root.join(".git").exists() && !paths::is_off_limits(&root) {
        return Some(root);
    }
    let folder = fs::canonicalize(folder).ok()?;
    let known = list().unwrap_or_default();
    folder
        .ancestors()
        .find(|dir| known.iter().any(|project| project.root == **dir) && !paths::is_off_limits(dir))
        .or_else(|| {
            let is_one_missing = known.iter().any(|project| !project.root.exists());
            folder
                .ancestors()
                .filter(|_| is_one_missing)
                .find(|dir| !paths::is_off_limits(dir) && place::has_memory(dir))
        })
        .map(Path::to_path_buf)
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
    })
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
