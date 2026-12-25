//! Decides which files belong in the memory.

use crate::tracked::Tracked;
use ignore::{DirEntry, Walk, WalkBuilder};
use std::path::{Path, PathBuf};

pub const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// Other people's code and caches. They stay out even when Git tracks them.
const FOREIGN_DIRS: &[&str] = &[
    "node_modules", "bower_components", "vendor", "third_party", "venv", "__pycache__", "pods",
    "deriveddata", "site-packages",
];
/// Usually output. What Git tracks in them is part of the project.
const OUTPUT_DIRS: &[&str] = &["target", "dist", "build", "out", "coverage"];
const LOCKFILES: &[&str] = &[
    "package-lock.json", "npm-shrinkwrap.json", "pnpm-lock.yaml", "go.sum", "bun.lockb",
    "package.resolved", "gradle.lockfile", "packages.lock.json",
];
const SKIPPED_EXTENSIONS: &[&str] = &[
    // Images, media and fonts.
    "png", "jpg", "jpeg", "gif", "webp", "avif", "ico", "icns", "bmp", "tif", "tiff", "psd", "heic",
    "mp3", "wav", "ogg", "flac", "m4a", "mp4", "mov", "avi", "mkv", "webm", "woff", "woff2", "ttf",
    "otf", "eot",
    // Documents and archives.
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "zip", "gz", "tgz", "bz2", "xz", "zst", "7z",
    "rar", "tar", "jar", "war", "dmg", "iso",
    // Compiled code and data.
    "exe", "dll", "so", "dylib", "a", "o", "obj", "lib", "rlib", "rmeta", "class", "pyc", "pyo",
    "wasm", "bin", "dat", "db", "sqlite", "sqlite3", "parquet", "npy", "pt", "onnx", "gguf",
    // Generated text.
    "lock", "map", "snap", "log",
    // Keys.
    "pem", "key", "p12", "pfx", "jks", "keystore", "ppk", "env", "asc", "gpg", "kdbx",
];

/// Whether `path` is inside a folder of output or of other people's code.
pub fn is_generated(path: &str) -> bool {
    let folders = path.rsplit_once('/').map_or("", |(folders, _)| folders);
    folders.split('/').any(|name| {
        let name = name.to_lowercase();
        is_output(&name) || is_foreign(&name)
    })
}

fn is_output(name: &str) -> bool {
    OUTPUT_DIRS.contains(&name)
}

fn is_foreign(name: &str) -> bool {
    FOREIGN_DIRS.contains(&name)
}

/// What a scan of `root` leaves out because it is generated.
struct Generated {
    root: PathBuf,
    tracked: std::sync::Arc<Tracked>,
}

impl Generated {
    fn of(root: &Path) -> Self {
        Self { root: root.to_owned(), tracked: Tracked::of(root, is_output, is_foreign) }
    }

    fn has(&self, entry: &DirEntry) -> bool {
        let is_dir = entry.file_type().is_some_and(|kind| kind.is_dir());
        let Ok(path) = entry.path().strip_prefix(&self.root) else { return false };
        let mut names = path.iter().peekable();
        while let Some(name) = names.next() {
            if names.peek().is_none() && !is_dir {
                return false;
            }
            let name = name.to_string_lossy().to_lowercase();
            if is_foreign(&name) {
                return true;
            }
            if is_output(&name) {
                return !self.tracked.has(&slashed(path));
            }
        }
        false
    }
}

fn slashed(path: &Path) -> String {
    path.iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>().join("/")
}

pub fn walker(root: &Path) -> Walk {
    let generated = Generated::of(root);
    builder(root)
        .filter_entry(move |entry| entry.depth() == 0 || (wanted(entry) && !generated.has(entry)))
        .build()
}

/// Visits only the folders that lead to `target`, so it is judged by the same rules as a full scan.
pub fn walker_to(root: &Path, target: PathBuf) -> Walk {
    let generated = Generated::of(root);
    builder(root)
        .filter_entry(move |entry| {
            entry.depth() == 0 || (target.starts_with(entry.path()) && wanted(entry) && !generated.has(entry))
        })
        .build()
}

fn builder(root: &Path) -> WalkBuilder {
    let mut builder = WalkBuilder::new(root);
    builder.hidden(false).parents(false).require_git(false);
    builder
}

fn wanted(entry: &DirEntry) -> bool {
    let name = entry.file_name().to_string_lossy().to_lowercase();
    match entry.file_type() {
        Some(kind) if kind.is_dir() => name == ".github" || !name.starts_with('.'),
        Some(kind) if kind.is_file() => wanted_file(&name),
        _ => false,
    }
}

/// Bytes on disk of the project's own files, for the whole project (the empty path) and for every folder.
/// Images and other files the memory does not read count too. Generated folders, what Git ignores
/// and Git's own data do not.
pub fn sizes(root: &Path) -> std::collections::BTreeMap<String, u64> {
    use std::collections::{BTreeMap, HashMap};
    let generated = Generated::of(root);
    let own = move |entry: &DirEntry| {
        !entry.file_name().eq_ignore_ascii_case(".git") && (entry.depth() == 0 || !generated.has(entry))
    };
    let mut direct: HashMap<PathBuf, u64> = HashMap::new();
    for entry in builder(root).filter_entry(own).build().flatten() {
        let Some(meta) = entry.metadata().ok().filter(|meta| meta.is_file()) else { continue };
        let Some(folder) = entry.path().parent() else { continue };
        match direct.get_mut(folder) {
            Some(bytes) => *bytes += meta.len(),
            None => drop(direct.insert(folder.to_owned(), meta.len())),
        }
    }
    let mut sizes = BTreeMap::from([(String::new(), 0)]);
    for (folder, bytes) in direct {
        let Ok(inside) = folder.strip_prefix(root) else { continue };
        for folder in inside.ancestors() {
            *sizes.entry(slashed(folder)).or_default() += bytes;
        }
    }
    sizes
}

/// Whether Git has started or stopped tracking files in folders of output since the last look.
pub fn tracks_others(root: &Path) -> bool {
    Tracked::changed(root, is_output, is_foreign)
}

/// `path` is relative to `root`. It may be a folder, or be gone already.
pub fn may_matter(root: &Path, path: &Path) -> bool {
    let mut names = path.iter().map(|name| name.to_string_lossy().to_lowercase()).peekable();
    while let Some(name) = names.next() {
        if names.peek().is_none() && matches!(name.as_str(), ".gitignore" | ".ignore") {
            return true;
        }
        if name != ".github" && (name.starts_with('.') || is_foreign(&name)) {
            return false;
        }
        if is_output(&name) && !Tracked::of(root, is_output, is_foreign).has(&slashed(path)) {
            return false;
        }
        if names.peek().is_none() {
            return wanted_file(&name);
        }
    }
    true
}

fn wanted_file(name: &str) -> bool {
    let (stem, extension) = name.rsplit_once('.').unwrap_or((name, ""));
    let secret = name.starts_with("credentials")
        || name.starts_with("service-account")
        || name.starts_with("service_account")
        || stem == "secrets"
        || name.starts_with("id_") && matches!(extension, "" | "pub" | "txt" | "bak" | "old");
    !(name.starts_with('.')
        || secret
        || store::holds_secrets(name)
        || LOCKFILES.contains(&name)
        || SKIPPED_EXTENSIONS.contains(&extension)
        || name.contains(".min.")
        || name.contains(".env."))
}

#[cfg(test)]
mod tests {
    use super::{sizes, wanted_file};
    use std::{fs, path::Path};

    #[test]
    fn sizes_add_up_the_projects_own_files() {
        let dir = tempfile::tempdir().unwrap();
        let (root, outside) = (dir.path().join("project"), dir.path().join("outside"));
        let write = |base: &Path, path: &str, bytes: usize| {
            let path = base.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, vec![b'x'; bytes]).unwrap();
        };
        write(&root, "a.rs", 100);
        fs::write(root.join(".gitignore"), "/private\n").unwrap();
        write(&root, "src/b.rs", 20);
        write(&root, "src/deep/c.rs", 3);
        write(&root, "src/deep/logo.png", 4000);
        for skipped in [".git/objects/x", "private/x", "node_modules/m/x.js", "target/debug/x", "src/node_modules/x"] {
            write(&root, skipped, 50_000);
        }
        write(&outside, "big.rs", 70_000);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, root.join("linked")).unwrap();
            std::os::unix::fs::symlink(outside.join("big.rs"), root.join("src/linked.rs")).unwrap();
        }
        let sizes = sizes(&root);
        let found: Vec<_> = sizes.iter().map(|(folder, bytes)| (folder.as_str(), *bytes)).collect();
        assert_eq!(found, [("", 4132), ("src", 4023), ("src/deep", 4003)]);
    }

    #[test]
    fn keeps_sources_and_skips_secrets_and_noise() {
        for name in ["main.rs", "readme.md", "makefile", "id_generator.rs", "environment.ts"] {
            assert!(wanted_file(name), "{name}");
        }
        for name in [
            ".env", ".env.local", "prod.env", "app.env.json", "server.pem", "tls.key", "prod.tfvars", "id_rsa",
            "id_ed25519.pub", "credentials.json", "credentials", "secrets.yaml", "cargo.lock",
            "package-lock.json", "app.min.js", "logo.png",
        ] {
            assert!(!wanted_file(name), "{name}");
        }
    }
}
