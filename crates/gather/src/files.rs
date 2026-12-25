//! Which files may be read, and their text by lines.

use ignore::{DirEntry, WalkBuilder, overrides::OverrideBuilder};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const MAX_READ: u64 = 8 * 1024 * 1024;
pub const MAX_SEARCHED: u64 = 1024 * 1024;

/// Folders nobody writes by hand. Everything else is left to the ignore files.
const SKIPPED_DIRS: &[&str] = &[".git", ".hg", ".svn", ".memorie", "node_modules", "__pycache__", ".venv"];

pub struct Text {
    /// Without line ends. Credentials are masked; every other line is as in the file.
    pub lines: Vec<String>,
    pub masked: Vec<usize>,
    /// What the header says about them.
    pub line_ends: &'static str,
}

/// The file an agent named, relative to the root, or why it cannot be read.
pub fn locate(root: &Path, named: &str) -> Result<String, String> {
    let real = fs::canonicalize(root.join(named)).map_err(|_| "not found".to_owned())?;
    let inside = real
        .strip_prefix(root)
        .map_err(|_| "outside the project, refused".to_owned())?;
    let path = slashed(inside);
    if !store::is_plain_path(&path) {
        return Err("its name is not one plain line, refused".into());
    }
    if is_secret(&path) || is_secret(named) {
        return Err("may hold secrets, refused".into());
    }
    if real.is_dir() {
        return Err(format!("is a folder; use glob \"{}/**\"", as_glob(&path)));
    }
    if !real.is_file() {
        return Err("not a regular file, refused".into());
    }
    let target = real.clone();
    let listed = builder(root)
        .filter_entry(move |entry| target.starts_with(entry.path()) && wanted(entry))
        .build()
        .flatten()
        .any(|entry| entry.path() == real);
    if !listed {
        return Err("ignored by the project's ignore files; open it with your own read tool if you need it".into());
    }
    Ok(path)
}

/// Whether a file the memory already has may be given. It was chosen by the ignore files when it was read, so
/// only what may have changed since is looked at.
pub fn is_open(root: &Path, path: &str) -> bool {
    !is_secret(path) && fs::canonicalize(root.join(path)).is_ok_and(|real| real.starts_with(root) && real.is_file())
}

/// Every file that may be read, sorted by path. Links are not followed.
pub fn walk(root: &Path) -> impl Iterator<Item = (String, u64)> {
    let base = root.to_owned();
    builder(root)
        .filter_entry(wanted)
        .sort_by_file_name(|one, other| one.cmp(other))
        .build()
        .flatten()
        .filter(|entry| entry.file_type().is_some_and(|kind| kind.is_file()))
        .filter_map(move |entry| {
            let path = Some(slashed(entry.path().strip_prefix(&base).ok()?)).filter(|path| store::is_plain_path(path))?;
            Some((path, entry.metadata().ok()?.len()))
        })
}

fn builder(root: &Path) -> WalkBuilder {
    let mut builder = WalkBuilder::new(root);
    builder.hidden(false).parents(false).require_git(false);
    builder
}

fn wanted(entry: &DirEntry) -> bool {
    if entry.depth() == 0 {
        return true;
    }
    let name = entry.file_name().to_string_lossy();
    // Some names only tell something together with their folder.
    let folder = entry.path().parent().and_then(Path::file_name).map(|name| name.to_string_lossy());
    if folder.is_some_and(|folder| is_login(&folder, &name)) {
        return false;
    }
    let is_dir = entry.file_type().is_some_and(|kind| kind.is_dir());
    !(is_dir && SKIPPED_DIRS.contains(&name.as_ref())) && !is_secret(&name)
}

fn is_login(folder: &str, name: &str) -> bool {
    let pair = (folder.to_lowercase(), name.to_lowercase());
    matches!((pair.0.as_str(), pair.1.as_str()), (".docker", "config.json") | ("gh", "hosts.yml"))
}

fn is_secret(path: &str) -> bool {
    let mut names = path.rsplit(['/', '\\']);
    if let (Some(name), Some(folder)) = (names.next(), names.next())
        && is_login(folder, name)
    {
        return true;
    }
    path.split(['/', '\\']).any(|name| {
        let name = name.to_lowercase();
        matches!(name.as_str(), ".ssh" | ".aws" | ".gnupg" | ".kube" | ".envrc" | ".dockercfg" | ".vault-token" | "kubeconfig" | "auth.json" | ".env~")
            || name.ends_with(".tfstate")
            || name.contains(".tfstate.")
    }) || store::holds_secrets(path)
        || {
            let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_lowercase();
            let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
            let is_data = matches!(extension, "" | "json" | "yaml" | "yml" | "toml" | "ini" | "txt" | "xml" | "csv");
            is_data && (name.contains("credential") || name.contains("secret"))
        }
}

/// The text of a file of the project, or why there is none.
pub fn load(root: &Path, path: &str, limit: u64) -> Result<Text, String> {
    let full: PathBuf = root.join(path);
    let size = fs::metadata(&full).map_err(|error| error.to_string())?.len();
    if size > limit {
        return Err(format!("{} kB, over the {} kB limit", size / 1024, limit / 1024));
    }
    let bytes = fs::read(&full).map_err(|error| error.to_string())?;
    if bytes.contains(&0) {
        return Err(format!("binary, {} bytes", bytes.len()));
    }
    let text = String::from_utf8(bytes).map_err(|_| format!("not UTF-8 text, {size} bytes"))?;
    hide(&text).ok_or_else(|| "holds a private key, refused".into())
}

/// Masks credentials line by line, so the numbers stay those of the file.
fn hide(text: &str) -> Option<Text> {
    let split = |text: &str| -> Vec<String> {
        let text = text.strip_suffix('\n').unwrap_or(text);
        text.split('\n').map(str::to_owned).collect()
    };
    if text.is_empty() {
        return Some(Text { lines: Vec::new(), masked: Vec::new(), line_ends: "" });
    }
    let original = split(text);
    let mut safe = split(&digest::redact(text));
    if safe.len() != original.len() {
        // A private key takes several lines and its mask only one.
        let mut open = false;
        let kept: Vec<&str> = original
            .iter()
            .map(|line| {
                let starts = line.contains("-----BEGIN") && line.contains("PRIVATE KEY");
                let ends = line.contains("-----END") && line.contains("PRIVATE KEY");
                let hidden = open || starts;
                open = (open || starts) && !ends;
                if hidden { "[redacted]" } else { line }
            })
            .collect();
        safe = split(&digest::redact(&kept.join("\n")));
        safe.resize(safe.len().max(original.len()), String::new());
        if safe.len() != original.len() {
            return None;
        }
    }
    let masked = (0..safe.len()).filter(|at| safe[*at] != original[*at]).map(|at| at + 1).collect();
    let line_ends = match (text.matches("\r\n").count(), text.matches('\n').count()) {
        (0, _) => "",
        (crlf, all) if crlf == all => ", CRLF",
        _ => ", some CRLF",
    };
    for line in &mut safe {
        if line.ends_with('\r') {
            line.pop();
        }
    }
    Some(Text { lines: safe, masked, line_ends })
}

/// Tells which paths a file, a folder or a glob covers.
pub fn matcher(root: &Path, wanted: &str) -> Result<impl Fn(&str) -> bool + use<>, String> {
    let wanted = relative(root, wanted.trim());
    let is_glob = wanted.contains(['*', '?', '[', '{']) && !root.join(&wanted).exists();
    let glob = OverrideBuilder::new(root)
        .add(if is_glob { &wanted } else { "*" })
        .and_then(|builder| builder.build())
        .map_err(|error| error.to_string())?;
    let root = root.to_owned();
    Ok(move |path: &str| {
        if is_glob {
            return glob.matched(root.join(path), false).is_whitelist();
        }
        wanted.is_empty()
            || wanted == "."
            || path.strip_prefix(&wanted).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}

/// A path or glob as seen from the root. One that leaves the project covers nothing.
fn relative(root: &Path, wanted: &str) -> String {
    // What exists is resolved; the rest may be a pattern.
    let full = root.join(wanted);
    let inside = full.ancestors().find_map(|folder| {
        let real = fs::canonicalize(folder).ok()?;
        let rest = full.strip_prefix(folder).ok()?;
        Some(slashed(real.strip_prefix(root).ok()?.join(rest).as_path()))
    });
    inside.unwrap_or_else(|| wanted.trim_start_matches("./").trim_end_matches('/').to_owned())
}

/// The path of a folder, written so that a glob takes it literally.
pub fn as_glob(path: &str) -> String {
    let mut text = String::with_capacity(path.len());
    for letter in path.chars() {
        match letter {
            '*' | '?' | '[' | ']' | '{' | '}' => text.extend(['[', letter, ']']),
            _ => text.push(letter),
        }
    }
    text
}

fn slashed(path: &Path) -> String {
    path.iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>().join("/")
}
