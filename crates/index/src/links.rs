//! Finds which project files a file refers to.

use regex::Regex;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::LazyLock,
};

const MAX_LINKS: usize = 200;
const EXTENSIONS: &[&str] = &[
    "ts", "tsx", "js", "jsx", "mjs", "cjs", "vue", "svelte", "css", "scss", "json", "md", "mdx", "py",
    "rb", "php", "h", "hpp", "dart", "lua",
];

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("valid pattern")
}

static QUOTED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?:\bfrom|\bimport|\brequire(?:_relative|_once)?|\binclude(?:_once)?|@import|@use|\bhref=|\bsrc=)\s*\(?\s*["'<]([^"'<>\s]+)["'>]"#,
    )
});
static MARKDOWN: LazyLock<Regex> = LazyLock::new(|| pattern(r"\]\(<?([^)\s>]+)"));
static MENTION: LazyLock<Regex> = LazyLock::new(|| pattern(r"[\w@.\-/]*[\w\-]\.[A-Za-z][A-Za-z0-9]{0,9}\b"));
static PYTHON: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?m)^[ \t]*(?:from[ \t]+(\.*[\w.]*)[ \t]+import[ \t]+\(?([\w, \t]+)|import[ \t]+([\w., \t]+))")
});
static DOTTED: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?m)^\s*import\s+(?:static\s+)?([\w.]+)"));
static RUST_MOD: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;"));
static RUST_USE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?use\s+((?:\w+::)*)(?:\{([^;]*)\}|(\w+))")
});

/// The files of the project, ready to resolve references.
pub struct Paths {
    all: HashSet<String>,
    by_name: HashMap<String, Vec<String>>,
}

impl Paths {
    pub fn new(paths: impl IntoIterator<Item = String>) -> Self {
        let all: HashSet<String> = paths.into_iter().collect();
        let mut by_name: HashMap<String, Vec<String>> = HashMap::new();
        for path in &all {
            by_name.entry(file_name(path).to_owned()).or_default().push(path.clone());
        }
        Self { all, by_name }
    }

    fn known(&self, path: &str) -> Option<String> {
        self.all.get(path).cloned()
    }

    /// The only file whose path ends in `suffix`.
    fn unique(&self, suffix: &str) -> Option<String> {
        let mut matches = self.by_name.get(file_name(suffix))?.iter().filter(|path| {
            path.strip_suffix(suffix)
                .is_some_and(|rest| rest.is_empty() || rest.ends_with('/'))
        });
        let first = matches.next()?;
        matches.next().is_none().then(|| first.clone())
    }

    /// A bare file name in code only counts for its own folder: elsewhere it is often sample data.
    fn mention(&self, folder: &str, text: &str, document: bool) -> Option<String> {
        let near = join(folder, text).and_then(|path| self.known(&path));
        if near.is_some() || text.starts_with("..") || !(document || text.contains('/')) {
            return near;
        }
        let text = text.trim_start_matches("./").trim_start_matches('/');
        self.known(text).or_else(|| self.unique(text))
    }

    /// Resolves an import path that may leave out the extension or the index file.
    fn module(&self, folder: &str, spec: &str) -> Option<String> {
        let spec = spec.split(['#', '?']).next().filter(|spec| !spec.is_empty())?;
        if spec.contains("://") || spec.starts_with("mailto:") {
            return None;
        }
        if spec.starts_with('.') {
            return self.complete(&join(folder, spec)?);
        }
        if let Some(rest) = spec.strip_prefix("@/").or_else(|| spec.strip_prefix("~/")) {
            return self.complete(&format!("src/{rest}")).or_else(|| self.complete(rest));
        }
        let spec = spec.trim_start_matches('/');
        let near = join(folder, spec)?;
        if spec.contains(['/', '.']) {
            self.complete(&near).or_else(|| self.complete(spec))
        } else {
            None
        }
    }

    fn complete(&self, path: &str) -> Option<String> {
        let path = path.trim_end_matches('/');
        self.known(path)
            .or_else(|| EXTENSIONS.iter().find_map(|end| self.known(&format!("{path}.{end}"))))
            .or_else(|| {
                // TypeScript sources import each other with the compiled extension.
                let bare = path.strip_suffix(".js").or_else(|| path.strip_suffix(".jsx"))?;
                ["ts", "tsx"].iter().find_map(|end| self.known(&format!("{bare}.{end}")))
            })
            .or_else(|| {
                ["index.ts", "index.tsx", "index.js", "index.jsx", "README.md"]
                    .iter()
                    .find_map(|name| self.known(&format!("{path}/{name}")))
            })
    }

    fn rust_module(&self, base: &str, name: &str) -> Option<String> {
        let path = if base.is_empty() { name.to_owned() } else { format!("{base}/{name}") };
        self.known(&format!("{path}.rs"))
            .or_else(|| self.known(&format!("{path}/mod.rs")))
    }

    /// The deepest module file named by the start of `segments`.
    fn rust_path(&self, path: &str, segments: &[&str]) -> Option<String> {
        let (first, mut rest) = segments.split_first()?;
        let mut base = match *first {
            "crate" => crate_folder(path)?,
            "self" => module_folder(path),
            "super" => parent(&module_folder(path)).to_owned(),
            name => {
                return self
                    .rust_module(&module_folder(path), name)
                    .or_else(|| self.unique(&format!("{}/src/lib.rs", name.replace('_', "-"))))
                    .or_else(|| self.unique(&format!("{name}/src/lib.rs")));
            }
        };
        while let Some(("super", after)) = rest.split_first().map(|(name, after)| (*name, after)) {
            base = parent(&base).to_owned();
            rest = after;
        }
        let mut found = None;
        for name in rest {
            let Some(module) = self.rust_module(&base, name) else { break };
            found = Some(module);
            base = if base.is_empty() { (*name).to_owned() } else { format!("{base}/{name}") };
        }
        found
    }

    fn python(&self, folder: &str, module: &str) -> Option<String> {
        let name = module.trim_start_matches('.');
        let dots = module.len() - name.len();
        let name = name.replace('.', "/");
        let find = |base: &str| {
            let path = [base, &name].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("/");
            self.known(&format!("{path}.py"))
                .or_else(|| self.known(&format!("{path}/__init__.py")))
        };
        if dots > 0 {
            let mut base = folder;
            for _ in 1..dots {
                base = parent(base);
            }
            return find(base);
        }
        if name.is_empty() {
            return None;
        }
        find(folder)
            .or_else(|| find(""))
            .or_else(|| find("src"))
            .or_else(|| name.contains('/').then(|| self.unique(&format!("{name}.py"))).flatten())
    }

    /// Every project file that `text`, the content of `path`, refers to.
    pub fn links(&self, path: &str, text: &str) -> Vec<String> {
        let folder = parent(path);
        let document = matches!(path.rsplit('.').next(), Some("md" | "mdx" | "markdown" | "txt" | "rst"));
        let mut found = BTreeSet::new();
        for reference in QUOTED.captures_iter(text).chain(MARKDOWN.captures_iter(text)) {
            found.extend(self.module(folder, &reference[1]));
        }
        for mention in MENTION.find_iter(text) {
            if self.by_name.contains_key(file_name(mention.as_str())) {
                found.extend(self.mention(folder, mention.as_str(), document));
            }
        }
        match path.rsplit('.').next() {
            Some("rs") => self.rust(path, text, &mut found),
            Some("py" | "pyi") => {
                for import in PYTHON.captures_iter(text) {
                    if let Some(module) = import.get(1).map(|module| module.as_str()) {
                        let separator = if module.ends_with('.') { "" } else { "." };
                        found.extend(self.python(folder, module).filter(|_| !module.ends_with('.')));
                        for name in import[2].split(',').filter_map(|name| name.split_whitespace().next()) {
                            found.extend(self.python(folder, &format!("{module}{separator}{name}")));
                        }
                    } else {
                        for name in import[3].split(',').filter_map(|name| name.split_whitespace().next()) {
                            found.extend(self.python(folder, name));
                        }
                    }
                }
            }
            Some(end @ ("java" | "kt" | "scala")) => {
                for import in DOTTED.captures_iter(text) {
                    found.extend(self.unique(&format!("{}.{end}", import[1].replace('.', "/"))));
                }
            }
            _ => {}
        }
        found.remove(path);
        found.into_iter().take(MAX_LINKS).collect()
    }

    fn rust(&self, path: &str, text: &str, found: &mut BTreeSet<String>) {
        for module in RUST_MOD.captures_iter(text) {
            found.extend(self.rust_module(&module_folder(path), &module[1]));
        }
        for import in RUST_USE.captures_iter(text) {
            let prefix: Vec<&str> = import[1].split("::").filter(|part| !part.is_empty()).collect();
            let names = import.get(2).map_or(&import[0][..0], |group| group.as_str());
            let single = import.get(3).map(|name| name.as_str());
            for name in names.split([',', '{', '}']).map(str::trim).chain(single) {
                let mut segments = prefix.clone();
                segments.extend(name.split("::").map(|part| part.split_whitespace().next().unwrap_or("")));
                found.extend(self.rust_path(path, &segments));
            }
        }
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// The folder that holds the child modules of a Rust file.
fn module_folder(path: &str) -> String {
    match file_name(path) {
        "lib.rs" | "main.rs" | "mod.rs" | "build.rs" => parent(path).to_owned(),
        _ => path.trim_end_matches(".rs").to_owned(),
    }
}

fn crate_folder(path: &str) -> Option<String> {
    if path.starts_with("src/") {
        return Some("src".to_owned());
    }
    path.rfind("/src/").map(|at| path[..at + 4].to_owned())
}

/// `None` when the path leaves the project.
fn join(folder: &str, relative: &str) -> Option<String> {
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in relative.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            name => parts.push(name),
        }
    }
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links(files: &[&str], path: &str, text: &str) -> Vec<String> {
        Paths::new(files.iter().map(|file| (*file).to_owned())).links(path, text)
    }

    #[test]
    fn javascript_imports() {
        let files = ["src/a.ts", "src/b.ts", "src/ui/index.tsx", "src/c.js", "lib/d.ts"];
        let text = "import b from './b.js'\nimport { x } from \"@/ui\"\nconst c = require('./c')\nimport '../lib/d'\nimport 'react'";
        assert_eq!(links(&files, "src/a.ts", text), ["lib/d.ts", "src/b.ts", "src/c.js", "src/ui/index.tsx"]);
    }

    #[test]
    fn rust_modules() {
        let files = [
            "crates/app/src/lib.rs", "crates/app/src/pay.rs", "crates/app/src/pay/card.rs",
            "crates/app/src/user.rs", "crates/store/src/lib.rs",
        ];
        assert_eq!(
            links(&files, "crates/app/src/lib.rs", "pub mod pay;\nuse crate::{user::User, pay::card};\nuse store::Store;"),
            ["crates/app/src/pay.rs", "crates/app/src/pay/card.rs", "crates/app/src/user.rs", "crates/store/src/lib.rs"]
        );
        assert_eq!(links(&files, "crates/app/src/pay/card.rs", "use super::super::user::User;"), ["crates/app/src/user.rs"]);
    }

    #[test]
    fn python_and_java_imports() {
        let files = ["app/a.py", "app/b.py", "app/db/__init__.py", "x/com/acme/Pay.java", "x/com/acme/Main.java"];
        assert_eq!(links(&files, "app/a.py", "from . import b\nfrom app.db import run\nimport os"), ["app/b.py", "app/db/__init__.py"]);
        assert_eq!(links(&files, "x/com/acme/Main.java", "import com.acme.Pay;"), ["x/com/acme/Pay.java"]);
    }

    #[test]
    fn documents_and_mentions() {
        let files = ["README.md", "docs/setup.md", "src/pay.rs", "a/mod.rs", "b/mod.rs"];
        let text = "See [setup](docs/setup.md#start), `src/pay.rs:12` and mod.rs. https://example.com/x.md";
        assert_eq!(links(&files, "README.md", text), ["docs/setup.md", "src/pay.rs"]);
        assert_eq!(links(&files, "docs/setup.md", "Back to ../README.md and pay.rs."), ["README.md", "src/pay.rs"]);
        assert_eq!(links(&files, "docs/setup.js", "['pay.rs', 'src/pay.rs', 'setup.md']"), ["docs/setup.md", "src/pay.rs"]);
        assert!(links(&files, "docs/setup.js", "['pay.rs']").is_empty());
    }
}
