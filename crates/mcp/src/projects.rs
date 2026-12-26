//! Which project a request is about, when one server works for all of them.

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};
use store::{Store, is_off_limits, registry};

/// How many projects are named to an agent that did not say which one it means.
const MAX_KNOWN: usize = 20;

struct Open {
    store: Store,
    // Without a watcher each answer still reads what changed.
    _watcher: Option<watch::Watcher>,
    in_use: bool,
}

#[derive(Default)]
pub struct Projects {
    /// Where the client started the server.
    cwd: Option<PathBuf>,
    /// The only project, when the server was started for one.
    fixed: Option<PathBuf>,
    /// What the client says it has open.
    roots: Vec<PathBuf>,
    /// Projects the agent named itself.
    named: Vec<PathBuf>,
    open: BTreeMap<PathBuf, Open>,
}

impl Projects {
    pub fn fixed(store: Store, in_use: bool) -> Self {
        let root = store.root.clone();
        let open = Open { store, _watcher: None, in_use };
        Self {
            fixed: Some(root.clone()),
            open: BTreeMap::from([(root, open)]),
            ..Self::default()
        }
    }

    pub fn any() -> Self {
        Self {
            cwd: env::current_dir().ok(),
            ..Self::default()
        }
    }

    /// Whether the project is known without asking the client.
    pub fn is_settled(&self) -> bool {
        self.fixed.is_some() || self.here().is_some()
    }

    fn here(&self) -> Option<PathBuf> {
        registry::project_above(self.cwd.as_deref()?)
    }

    pub fn default_root(&self) -> Option<PathBuf> {
        self.fixed
            .clone()
            .or_else(|| self.here())
            .or_else(|| self.roots.first().cloned())
    }

    /// Whether the agent may mean another project: the client has several folders open, or one that
    /// is not a repository, such as a folder of notes from which it works on projects elsewhere.
    pub fn is_ambiguous(&self) -> bool {
        self.fixed.is_none()
            && (!self.is_settled() && self.roots.len() > 1
                || self.default_root().is_some_and(|root| !root.join(".git").exists()))
    }

    /// Takes the client's answer to `roots/list`. Real projects go first.
    pub fn set_roots(&mut self, answer: &Value) {
        let folders: Vec<PathBuf> = answer["roots"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|root| file_path(root["uri"].as_str()?))
            .collect();
        let (real, plain): (Vec<_>, Vec<_>) = folders
            .iter()
            .filter_map(|folder| {
                registry::project_above(folder)
                    .map(|root| (root, true))
                    .or_else(|| usable(folder).map(|root| (root, false)))
            })
            .partition(|(_, is_real)| *is_real);
        self.roots.clear();
        for (root, _) in real.into_iter().chain(plain) {
            if !self.roots.contains(&root) {
                self.roots.push(root);
            }
        }
    }

    /// The project of one tool call. `named` is the agent's own `project` argument.
    pub fn choose(&mut self, named: Option<&str>) -> Result<PathBuf> {
        if let Some(named) = named {
            let path = Path::new(named);
            ensure!(
                path.is_absolute(),
                "'project' must be the absolute path of the project's root folder, not '{named}'"
            );
            ensure!(path.is_dir(), "'project' is not a folder: {named}");
            let root = registry::project_above(path).or_else(|| usable(path)).with_context(|| {
                format!("{named} is not a project; send the project's own folder, never the home folder or a system one")
            })?;
            if !self.named.contains(&root) {
                self.named.push(root.clone());
            }
            return Ok(root);
        }
        if let Some(root) = self.default_root() {
            return Ok(root);
        }
        self.named.retain(|root| root.is_dir());
        if let [only] = &self.named[..] {
            return Ok(only.clone());
        }
        if let Some(gone) = self.cwd.as_deref().filter(|cwd| !cwd.is_dir()) {
            return Err(is_gone(gone));
        }
        let known: Vec<String> = registry::list()
            .unwrap_or_default()
            .iter()
            .filter(|project| project.root.is_dir())
            .take(MAX_KNOWN)
            .map(|project| format!("\n- {}", project.root.display()))
            .collect();
        let known = if known.is_empty() { String::new() } else { format!(" Projects with a memory:{}", known.concat()) };
        bail!(
            "Memorie cannot tell which project you are in. Repeat this call adding the argument \
             \"project\" with the absolute path of the project's root folder, for example \
             \"project\": \"/path/to/project\". Send it in every call.{known}"
        )
    }

    pub fn store(&mut self, root: &Path) -> Result<&Store> {
        // Checked on every call: the person may forget a project while its server runs.
        if registry::is_ignored(root).unwrap_or(false) {
            self.open.remove(root);
            bail!(
                "The person asked Memorie to forget this project, so nothing is read or saved here. Go on \
                 without the memory. Only if they want it back, run 'memorie join' in {}",
                root.display()
            );
        }
        // What is saved for a folder that moved would never be found again.
        if !root.is_dir() {
            self.open.remove(root);
            return Err(is_gone(root));
        }
        // Another project took this path, and it has a memory of its own.
        if self.open.get(root).is_some_and(|open| open.store.is_replaced()) {
            self.open.remove(root);
        }
        if !self.open.contains_key(root) {
            let store = Store::open(root)?;
            let _ = digest::repair(&store);
            let open = Open { store, _watcher: None, in_use: false };
            self.open.insert(root.to_owned(), open);
        }
        Ok(&self.open[root].store)
    }

    /// After the first call that worked, the project joins the person's list and is kept up to date.
    pub fn mark_in_use(&mut self, root: &Path) {
        let Some(open) = self.open.get_mut(root).filter(|open| !open.in_use) else {
            return;
        };
        // Work in a temporary folder is served, but it is not one of the person's projects.
        if !store::is_temporary(root) && !registry::add(root).unwrap_or(false) {
            return;
        }
        open.in_use = true;
        agent::tidy_apart(root);
        open._watcher = Store::open(root).ok().and_then(|mirror| {
            watch::start(root, move |_| {
                let _ = atlas::publish(&mirror);
                let _ = share::page::keep(&mirror);
            })
            .ok()
        });
    }
}

fn is_gone(root: &Path) -> anyhow::Error {
    anyhow!(
        "The project folder {} is gone, so nothing is read or saved. If it moved, repeat this call adding the \
         argument \"project\" with its new absolute path.",
        root.display()
    )
}

fn usable(folder: &Path) -> Option<PathBuf> {
    let folder = fs::canonicalize(folder).ok().filter(|folder| folder.is_dir())?;
    (!is_off_limits(&folder) && !registry::is_general(&folder)).then_some(folder)
}

/// The local path of a `file://` address.
fn file_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let raw = rest.as_bytes();
    let mut bytes = Vec::with_capacity(raw.len());
    let mut at = 0;
    while at < raw.len() {
        let escaped = (raw[at] == b'%')
            .then(|| raw.get(at + 1..at + 3))
            .flatten()
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        bytes.push(escaped.unwrap_or(raw[at]));
        at += if escaped.is_some() { 3 } else { 1 };
    }
    let path = String::from_utf8(bytes).ok()?;
    // Windows addresses look like file:///C:/work.
    Some(PathBuf::from(if cfg!(windows) { &path[1..] } else { &path[..] }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(unix)]
    fn addresses_become_paths() {
        assert_eq!(file_path("file:///a%20b/%C3%A9"), Some("/a b/é".into()));
        assert_eq!(file_path("file://localhost/a%"), Some("/a%".into()));
        assert_eq!(file_path("file://server/a"), None);
        assert_eq!(file_path("https://a/b"), None);
    }

    #[test]
    #[cfg(unix)]
    fn the_disk_and_the_home_folder_are_not_projects() {
        let home = PathBuf::from(env::var_os("HOME").unwrap());
        for folder in ["/".into(), "/usr".into(), home.clone(), home.parent().unwrap().to_owned()] {
            assert!(usable(&folder).is_none(), "{}", folder.display());
        }
    }

    #[test]
    fn a_folder_without_a_repository_lets_the_agent_name_another_project() {
        let dir = tempfile::tempdir().unwrap();
        let mut projects = Projects { roots: vec![dir.path().to_owned()], ..Projects::default() };
        assert!(projects.is_ambiguous());
        assert_eq!(projects.choose(None).unwrap(), dir.path());
        fs::create_dir(dir.path().join(".git")).unwrap();
        assert!(!projects.is_ambiguous());
    }
}
