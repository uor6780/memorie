//! What Git tracks inside folders that usually hold generated files.
//!
//! Many projects keep hand-written documents in a folder called `build` or `out`. Git's own list says
//! which files are part of the project. It is read straight from `.git/index`, without running Git.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
    time::SystemTime,
};

/// A folder with more tracked files than this holds published output, not documents.
const MAX_FILES: usize = 100;
const MAX_CACHED: usize = 16;

/// Paths relative to the project, with `/`.
#[derive(Default)]
pub struct Tracked {
    files: HashSet<String>,
    folders: HashSet<String>,
}

type Stamp = (SystemTime, u64);
type Cache = HashMap<PathBuf, (Stamp, Arc<Tracked>)>;
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Mutex::default);

impl Tracked {
    /// `ambiguous` tells the folder names that may hold either kind of file, and `never` those that
    /// only hold other people's code. The list is read again only when Git changes it.
    pub fn of(root: &Path, ambiguous: fn(&str) -> bool, never: fn(&str) -> bool) -> Arc<Self> {
        let Some((index, inside)) = find_index(root) else { return Arc::default() };
        let Some(stamp) = fs::metadata(&index).ok().and_then(|meta| Some((meta.modified().ok()?, meta.len()))) else {
            return Arc::default();
        };
        let mut cache = CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((_, tracked)) = cache.get(root).filter(|(known, _)| *known == stamp) {
            return tracked.clone();
        }
        let paths = fs::read(&index).ok().and_then(|bytes| paths(&bytes)).unwrap_or_default();
        let paths = paths.iter().filter_map(|path| path.strip_prefix(&inside));
        let tracked = Arc::new(Self::pick(paths, ambiguous, never));
        if cache.len() >= MAX_CACHED {
            cache.clear();
        }
        cache.insert(root.to_owned(), (stamp, tracked.clone()));
        tracked
    }

    /// Reads the list again and tells whether it differs from the last one read.
    pub fn changed(root: &Path, ambiguous: fn(&str) -> bool, never: fn(&str) -> bool) -> bool {
        let before = CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).get(root).map(|(_, tracked)| tracked.clone());
        let before = before.unwrap_or_default();
        Self::of(root, ambiguous, never).files != before.files
    }

    fn pick<'a>(paths: impl Iterator<Item = &'a str>, ambiguous: fn(&str) -> bool, never: fn(&str) -> bool) -> Self {
        let mut groups: HashMap<&str, Vec<&str>> = HashMap::new();
        for path in paths {
            let mut start = 0;
            let mut group = None;
            let mut foreign = false;
            for (at, _) in path.match_indices('/') {
                let name = path[start..at].to_lowercase();
                foreign |= never(&name);
                if group.is_none() && ambiguous(&name) {
                    group = Some(&path[..at]);
                }
                start = at + 1;
            }
            if let Some(group) = group.filter(|_| !foreign) {
                groups.entry(group).or_default().push(path);
            }
        }
        let mut tracked = Self::default();
        for path in groups.into_values().filter(|files| files.len() <= MAX_FILES).flatten() {
            tracked.files.insert(path.to_owned());
            for (at, _) in path.match_indices('/') {
                tracked.folders.insert(path[..at].to_owned());
            }
        }
        tracked
    }

    /// Whether a file, or a folder that leads to one, is tracked inside one of those folders.
    pub fn has(&self, path: &str) -> bool {
        self.files.contains(path) || self.folders.contains(path)
    }
}

/// Git's list of files, and the folder of the project inside the repository, as `folder/`.
fn find_index(root: &Path) -> Option<(PathBuf, String)> {
    for top in root.ancestors() {
        let git = top.join(".git");
        let Ok(meta) = fs::metadata(&git) else { continue };
        let folder = if meta.is_dir() {
            git
        } else {
            // A worktree or a submodule keeps its data elsewhere.
            let text = fs::read_to_string(&git).ok()?;
            top.join(text.strip_prefix("gitdir:")?.trim())
        };
        let inside = root.strip_prefix(top).ok()?;
        let inside: String = inside.iter().map(|name| format!("{}/", name.to_string_lossy())).collect();
        return Some((folder.join("index"), inside));
    }
    None
}

/// The paths in a Git index of version 2, 3 or 4. `None` when it is not one.
fn paths(bytes: &[u8]) -> Option<Vec<String>> {
    // Stat data, then the name of the content: 20 bytes, or 32 in a repository that uses SHA-256.
    read_paths(bytes, 20).or_else(|| read_paths(bytes, 32))
}

fn read_paths(bytes: &[u8], hash: usize) -> Option<Vec<String>> {
    let number = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let version = number(4)?;
    if bytes.get(..4)? != b"DIRC" || !(2..=4).contains(&version) {
        return None;
    }
    let count = number(8)? as usize;
    let mut found = Vec::with_capacity(count.min(bytes.len() / 60));
    let mut at = 12;
    let mut last: Vec<u8> = Vec::new();
    for _ in 0..count {
        let start = at;
        at += 40 + hash;
        let flags = u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?);
        at += if flags & 0x4000 != 0 { 4 } else { 2 };
        if version == 4 {
            let mut byte = *bytes.get(at)?;
            at += 1;
            let mut cut = usize::from(byte & 0x7f);
            while byte & 0x80 != 0 {
                byte = *bytes.get(at)?;
                at += 1;
                cut = cut.checked_add(1)?.checked_mul(128)? + usize::from(byte & 0x7f);
            }
            last.truncate(last.len().checked_sub(cut)?);
        } else {
            last.clear();
        }
        let rest = bytes.get(at..)?;
        let length = rest.iter().position(|byte| *byte == 0)?;
        last.extend_from_slice(&rest[..length]);
        // The length in the flags confirms that the entry was read from the right place.
        let told = usize::from(flags & 0xfff);
        if last.is_empty() || (told < 0xfff && told != last.len()) {
            return None;
        }
        at += length + 1;
        if version < 4 {
            at = start + (at - start).next_multiple_of(8);
        }
        found.push(String::from_utf8_lossy(&last).into_owned());
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An index of version 2 or 4 with these paths, in order.
    fn index(version: u32, hash: usize, files: &[&str]) -> Vec<u8> {
        let mut bytes = b"DIRC".to_vec();
        bytes.extend(version.to_be_bytes());
        bytes.extend((files.len() as u32).to_be_bytes());
        let mut last = "";
        for file in files {
            let start = bytes.len();
            bytes.extend(vec![7; 40 + hash]);
            bytes.extend((file.len() as u16).to_be_bytes());
            if version == 4 {
                let same = last.bytes().zip(file.bytes()).take_while(|(a, b)| a == b).count();
                bytes.push((last.len() - same) as u8);
                bytes.extend(&file.as_bytes()[same..]);
                bytes.push(0);
            } else {
                bytes.extend(file.as_bytes());
                bytes.push(0);
                while !(bytes.len() - start).is_multiple_of(8) {
                    bytes.push(0);
                }
            }
            last = file;
        }
        bytes
    }

    #[test]
    fn reads_every_version_of_the_list() {
        let files = ["README.md", "docs/build/a.md", "docs/build/long-name.md", "src/ñ.rs"];
        for (version, hash) in [(2, 20), (4, 20), (2, 32), (4, 32)] {
            assert_eq!(paths(&index(version, hash, &files)).unwrap(), files, "{version} {hash}");
        }
        for bad in [&b""[..], b"DIRC", b"DIRC\0\0\0\x02\0\0\0\x09abc", b"XXXX\0\0\0\x02\0\0\0\0"] {
            assert!(paths(bad).is_none());
        }
    }

    #[test]
    fn keeps_documents_and_leaves_out_large_output_and_foreign_code() {
        let many: Vec<String> = (0..=MAX_FILES).map(|n| format!("web/dist/{n}.js")).collect();
        let files = ["docs/build/a.md", "docs/build/deep/b.md", "build/node_modules/x/i.js", "src/a.rs"];
        let paths = files.into_iter().chain(many.iter().map(String::as_str));
        let tracked = Tracked::pick(paths, |name| matches!(name, "build" | "dist"), |name| name == "node_modules");
        for kept in ["docs", "docs/build", "docs/build/a.md", "docs/build/deep", "docs/build/deep/b.md"] {
            assert!(tracked.has(kept), "{kept}");
        }
        for left in ["web/dist", "web/dist/1.js", "build", "build/node_modules", "src/a.rs", "docs/build/new.md"] {
            assert!(!tracked.has(left), "{left}");
        }
    }
}
