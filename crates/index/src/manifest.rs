//! What the project's own settings say about the names its files import each other by: the names of Rust
//! crates, JavaScript packages and Go modules, and the path aliases of TypeScript.

use crate::mask;
use regex::Regex;
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("valid pattern")
}

static SECTION: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^\s*\[+\s*([\w.\-]+)"));
static VALUE: LazyLock<Regex> = LazyLock::new(|| pattern(r#"^\s*(name|path)\s*=\s*["']([^"']+)["']"#));
static PATHS: LazyLock<Regex> = LazyLock::new(|| pattern(r#""paths"\s*:\s*\{([^{}]*)\}"#));
static ALIAS: LazyLock<Regex> = LazyLock::new(|| pattern(r#""([^"]+)"\s*:\s*\[([^\]]*)\]"#));
static BASE: LazyLock<Regex> = LazyLock::new(|| pattern(r#""baseUrl"\s*:\s*"([^"]*)""#));
static NAME: LazyLock<Regex> = LazyLock::new(|| pattern(r#""name"\s*:\s*"([^"]+)""#));
static STRING: LazyLock<Regex> = LazyLock::new(|| pattern(r#""([^"]*)""#));
static GO_MODULE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^module\s+(\S+)"));
static MOD: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;"));

/// The path aliases of one `tsconfig.json`, for the files in its folder.
pub struct Aliases {
    pub folder: String,
    pub base: Option<String>,
    /// The name, such as `@app/*`, and the paths it stands for, from the base.
    pub names: Vec<(String, Vec<String>)>,
}

#[derive(Default)]
pub struct Manifests {
    /// The name of a crate as written in code, and the file at its root.
    pub crates: HashMap<String, String>,
    /// The folder of each JavaScript package, by name.
    pub packages: HashMap<String, String>,
    /// The path of each Go module, and its folder.
    pub modules: Vec<(String, String)>,
    /// The nearest folder first.
    pub aliases: Vec<Aliases>,
    /// The modules that `lib.rs` and `main.rs` declare, where a folder has both.
    pub shared: HashMap<String, [HashSet<String>; 2]>,
}

pub fn within(folder: &str, path: &str) -> String {
    match folder {
        "" => path.to_owned(),
        _ => format!("{folder}/{path}"),
    }
}

impl Manifests {
    pub fn read(all: &HashSet<String>, read: impl Fn(&str) -> Option<String>) -> Self {
        let mut found = Self::default();
        for path in all {
            let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
            match name {
                "Cargo.toml" => found.cargo(folder, &read(path).unwrap_or_default(), all),
                "package.json" => {
                    if let Some(name) = read(path).as_deref().and_then(package_name) {
                        found.packages.insert(name, folder.to_owned());
                    }
                }
                "go.mod" => {
                    if let Some(module) = read(path).as_deref().and_then(|text| GO_MODULE.captures(text)) {
                        found.modules.push((module[1].trim_matches('"').to_owned(), folder.to_owned()));
                    }
                }
                "main.rs" if all.contains(&within(folder, "lib.rs")) => {
                    let declared = |name| {
                        let text = mask::rust(&read(&within(folder, name)).unwrap_or_default());
                        MOD.captures_iter(&text).map(|module| module[1].to_owned()).collect()
                    };
                    found.shared.insert(folder.to_owned(), [declared("lib.rs"), declared("main.rs")]);
                }
                _ if name.ends_with(".json") && (name.starts_with("tsconfig") || name == "jsconfig.json") => {
                    found.aliases.extend(read(path).and_then(|text| aliases(folder, &text)));
                }
                _ => {}
            }
        }
        found.aliases.sort_by(|a, b| (b.folder.len(), &b.names).cmp(&(a.folder.len(), &a.names)));
        found.modules.sort_by_key(|(module, _)| std::cmp::Reverse(module.len()));
        found
    }

    fn cargo(&mut self, folder: &str, text: &str, all: &HashSet<String>) {
        let (mut package, mut name, mut root) = (None, None, "src/lib.rs".to_owned());
        let mut section = String::new();
        for line in text.lines() {
            if let Some(start) = SECTION.captures(line) {
                section = start[1].to_owned();
            } else if let Some(value) = VALUE.captures(line) {
                match (section.as_str(), &value[1]) {
                    ("package", "name") => package = Some(value[2].to_owned()),
                    ("lib", "name") => name = Some(value[2].to_owned()),
                    ("lib", "path") => root = value[2].to_owned(),
                    _ => {}
                }
            }
        }
        let root = within(folder, &root);
        if let Some(name) = name.or(package).filter(|_| all.contains(&root)) {
            self.crates.insert(name.replace('-', "_"), root);
        }
    }
}

/// The `name` of the package itself, not that of its author or of another entry.
fn package_name(text: &str) -> Option<String> {
    NAME.captures_iter(text).find_map(|name| {
        let before = &text[..name.get(0)?.start()];
        let open = before.matches(['{', '[']).count();
        (open == before.matches(['}', ']']).count() + 1).then(|| name[1].to_owned())
    })
}

fn aliases(folder: &str, text: &str) -> Option<Aliases> {
    let text: String = text.lines().filter(|line| !line.trim_start().starts_with("//")).map(|line| format!("{line}\n")).collect();
    let base = BASE.captures(&text).map(|base| base[1].to_owned());
    let names: Vec<_> = PATHS
        .captures(&text)
        .map(|paths| {
            let entries = ALIAS.captures_iter(paths.get(1).map_or("", |all| all.as_str()));
            entries.map(|entry| (entry[1].to_owned(), STRING.captures_iter(&entry[2]).map(|path| path[1].to_owned()).collect())).collect()
        })
        .unwrap_or_default();
    (base.is_some() || !names.is_empty()).then(|| Aliases { folder: folder.to_owned(), base, names })
}
