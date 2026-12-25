//! Finds which project files a file refers to.

use crate::{manifest::{Manifests, within}, mask, select};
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
/// Languages where a path that is not an import sits in a string, next to sample data.
const QUOTING: &[&str] = &[
    "rs", "py", "pyi", "js", "jsx", "mjs", "cjs", "ts", "tsx", "go", "java", "kt", "scala", "swift", "rb", "php", "c",
    "cc", "cpp", "h", "hpp", "cs", "dart", "lua",
];
/// A program that names at least this many paths that are not here, and more than those that are, holds
/// the paths of another project: a test with a made-up one, or a generator.
const MIN_INVENTED: usize = 3;

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("valid pattern")
}

static QUOTED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?:\bfrom|\bimport|\brequire(?:_relative|_once)?|\binclude(?:_once)?|@import|@use|\bhref=|\bsrc=)\s*\(?\s*["'<]([^"'<>\s]+)["'>]"#,
    )
});
static GO_IMPORT: LazyLock<Regex> = LazyLock::new(|| pattern(r#"(?m)^import\s*(?:\(([^)]*)\)|((?:[\w.]+\s+)?"[^"\n]+"))"#));
static GO_PATH: LazyLock<Regex> = LazyLock::new(|| pattern(r#"(?m)^[^/"\n]*"([^"\n]+)""#));
static CSS_URL: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"(?:@import|@use|@forward)\s+(?:url\(\s*)?["']?([^"'()\s;]+)|url\(\s*["']?([^"'()\s]+)"#));
static MARKDOWN: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?m)(?:\]\(|^ {0,3}\[[^\]\n]+\]:[ \t]+)<?([^)\s>]+)"));
static MENTION: LazyLock<Regex> = LazyLock::new(|| pattern(r"[\w@.\-/]*[\w\-]\.[A-Za-z][A-Za-z0-9]{0,9}\b"));
static PYTHON: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?m)^[ \t]*(?:from[ \t]+(\.*[ \t]*[\w.]*)[ \t]+import[ \t]*(?:\(([^)]*)|((?:[\w, \t]|\\\r?\n)+))|import[ \t]+((?:[\w., \t]|\\\r?\n)+))",
    )
});
static DOTTED: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?m)^\s*import\s+(?:static\s+)?([\w.]+)"));
static RUST_FILE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"(?:\binclude(?:_str|_bytes)?!\s*[(\[{]|#\[path\s*=)\s*"([^"\n]+)""#));
static RUST_MOD: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*([;{])"));
static RUST_USE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?:^|[;{}\])\s])use\s+([^;]+);"));
static RUST_PATH: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?:^|[^\w:$.])([a-z_]\w*(?:::\w+)+)"));

/// The files of the project, ready to resolve references.
pub struct Paths {
    all: HashSet<String>,
    by_name: HashMap<String, Vec<String>>,
    names: Manifests,
}

impl Paths {
    pub fn new(paths: impl IntoIterator<Item = String>) -> Self {
        let all: HashSet<String> = paths.into_iter().collect();
        let mut by_name: HashMap<String, Vec<String>> = HashMap::new();
        for path in &all {
            by_name.entry(file_name(path).to_owned()).or_default().push(path.clone());
        }
        Self { all, by_name, names: Manifests::default() }
    }

    /// `read` gives the text of a file, for the settings that say how the project names its parts.
    pub fn with_names(paths: impl IntoIterator<Item = String>, read: impl Fn(&str) -> Option<String>) -> Self {
        let mut paths = Self::new(paths);
        paths.names = Manifests::read(&paths.all, read);
        paths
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

    /// The file a path in the text of a document or a comment stands for. It may be written from its own
    /// folder, from the root, or from any folder in between.
    fn cited(&self, folder: &str, text: &str) -> Option<String> {
        if text.starts_with("//") {
            return None;
        }
        let near = join(folder, text).and_then(|path| self.known(&path));
        if near.is_some() || text.starts_with("..") {
            return near;
        }
        let text = text.trim_start_matches("./").trim_start_matches('/');
        self.known(text).or_else(|| self.unique(text))
    }

    /// The file a path in a program stands for. It has to be there exactly: from the folder of the
    /// program or from the root. A bare name only counts for that folder.
    fn exact(&self, folder: &str, mention: &Mention) -> Option<String> {
        let text = mention.text;
        if mention.follows_value {
            // What came before is not known, so only a path can be recognised, not a bare name.
            let text = text.trim_start_matches('/');
            let near = join(folder, text).and_then(|path| self.known(&path));
            return near.or_else(|| text.contains('/').then(|| self.known(text)).flatten());
        }
        if let Some(text) = text.strip_prefix('/') {
            return text.contains('/').then(|| self.known(text)).flatten();
        }
        let near = join(folder, text).and_then(|path| self.known(&path));
        near.or_else(|| text.contains('/').then(|| self.known(text.trim_start_matches("./"))).flatten())
    }

    /// A path in a program written from a folder that is neither its own nor the root, as in
    /// `join(UI, 'test/data.js')`. The program also has to name one of the folders left out.
    fn partial(&self, folder: &str, mention: &Mention, whole: &str) -> Option<String> {
        let text = match mention.follows_value {
            // `http://127.0.0.1:${port}/app.js`: the rest of the path is in the variable.
            true => mention.text.strip_prefix('/').filter(|name| !name.contains('/'))?,
            false => Some(mention.text).filter(|text| text.contains('/') && !text.starts_with(['.', '/']))?,
        };
        self.unique(text).filter(|file| {
            let left_out = file.strip_suffix(text).unwrap_or_default().trim_end_matches('/');
            format!("{folder}/").starts_with(&format!("{left_out}/")) || names_folder(whole, left_out)
        })
    }

    fn mentions(&self, path: &str, text: &str, document: bool, found: &mut BTreeSet<String>) {
        let folder = parent(path);
        let end = extension(path);
        let quoting = QUOTING.contains(&end);
        let mut invented = HashSet::new();
        let mut present = BTreeSet::new();
        let mut bare = BTreeSet::new();
        for each in MENTION.find_iter(text) {
            let named = self.by_name.contains_key(file_name(each.as_str()));
            if !named && !(quoting && each.as_str().contains('/')) {
                continue;
            }
            let mention = Mention::read(text, each.start(), each.as_str());
            let comment = !document && in_comment(text, each.start(), end);
            if comment && !mention.text.contains('/') {
                found.extend(self.exact(folder, &mention));
                continue;
            }
            if document || comment {
                if mention.follows_value {
                    continue;
                }
                match self.cited(folder, mention.text) {
                    Some(file) if !mention.text.contains('/') && parent(&file) != folder && !parent(&file).is_empty() => {
                        bare.insert(file);
                    }
                    Some(file) => drop(found.insert(file)),
                    None if mention.text.contains('/') => drop(invented.insert(file_name(mention.text))),
                    None => {}
                }
                continue;
            }
            let opened = end != "rs" && is_opened(text, each.start());
            let at_root = || (opened && from_root(text, each.start())).then(|| self.known(mention.text)).flatten();
            match at_root().or_else(|| self.exact(folder, &mention)).or_else(|| self.partial(folder, &mention, text)) {
                // Climbs from here, or is read right there: it is used, not told about.
                Some(file) if mention.text.starts_with("../") || opened => {
                    found.insert(file);
                }
                Some(file) => drop(present.insert(file)),
                None if quoting && looks_like_file(mention.text) && !select::is_generated(mention.text) => {
                    invented.insert(mention.text);
                }
                None => {}
            }
        }
        // A document that places `safety.py` in a folder that is not here does not mean ours.
        bare.retain(|file| !invented.contains(file_name(file)) && is_placed(file, folder, text));
        if document || !(quoting && invented.len() >= MIN_INVENTED && invented.len() > present.len()) {
            found.append(&mut present);
        }
        found.append(&mut bare);
    }

    /// Resolves an import path that may leave out the extension or the index file.
    fn module(&self, folder: &str, spec: &str) -> Option<String> {
        // `#name` is an alias in a program, and a place on the same page in a document.
        if spec.starts_with('#') {
            return self.named(folder, spec);
        }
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
        if let Some(found) = self.named(folder, spec) {
            return Some(found);
        }
        if let Some(rest) = spec.strip_prefix('/') {
            // The root of a site is often a folder of the project, such as `public`.
            let above = std::iter::successors(Some(folder), |folder| (!folder.is_empty()).then(|| parent(folder)));
            return above.map(|folder| within(folder, rest)).find_map(|path| self.complete(&path));
        }
        let near = join(folder, spec)?;
        if spec.contains(['/', '.']) {
            self.complete(&near).or_else(|| self.complete(spec))
        } else {
            None
        }
    }

    /// An import by an alias of TypeScript or by the name of a package of this project.
    fn named(&self, folder: &str, spec: &str) -> Option<String> {
        let own = |at: &str| at.is_empty() || folder == at || folder.starts_with(&format!("{at}/"));
        for aliases in self.names.aliases.iter().filter(|aliases| own(&aliases.folder)) {
            let base = join(&aliases.folder, aliases.base.as_deref().unwrap_or_default()).unwrap_or_default();
            for (name, paths) in &aliases.names {
                let rest = match name.split_once('*') {
                    Some((start, end)) => spec.strip_prefix(start).and_then(|rest| rest.strip_suffix(end)),
                    None => (spec == name).then_some(""),
                };
                let Some(rest) = rest else { continue };
                if let Some(found) = paths.iter().find_map(|path| self.complete(&join(&base, &path.replace('*', rest))?)) {
                    return Some(found);
                }
            }
            if aliases.base.is_some() && let Some(found) = self.complete(&within(&base, spec)) {
                return Some(found);
            }
        }
        let name = match spec.strip_prefix('@') {
            Some(_) => spec.match_indices('/').nth(1).map_or(spec, |(at, _)| &spec[..at]),
            None => spec.split('/').next()?,
        };
        let home = self.names.packages.get(name)?;
        match spec[name.len()..].trim_start_matches('/') {
            "" => ["src/index", "index", "lib/index", "src/main"]
                .iter()
                .find_map(|entry| self.complete(&within(home, entry)))
                .or_else(|| self.known(&within(home, "package.json"))),
            rest => self.complete(&within(home, rest)).or_else(|| self.complete(&within(home, &format!("src/{rest}")))),
        }
    }

    /// Go imports a folder. The file that stands for it has its name, or is the only one; a small
    /// package is linked whole.
    fn go(&self, import: &str) -> Vec<String> {
        const SMALL: usize = 8;
        let Some(folder) = self.names.modules.iter().find_map(|(module, home)| {
            let rest = import.strip_prefix(module.as_str())?;
            (rest.is_empty() || rest.starts_with('/')).then(|| join(home, rest)).flatten()
        }) else {
            return Vec::new();
        };
        let mut files: Vec<String> = self
            .all
            .iter()
            .filter(|path| parent(path) == folder && path.ends_with(".go") && !path.ends_with("_test.go"))
            .cloned()
            .collect();
        if files.len() > SMALL {
            let named = format!("{}.go", file_name(&folder));
            files.retain(|path| [named.as_str(), "doc.go"].contains(&file_name(path)));
        }
        files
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

    /// The folder that holds the child modules of a Rust file.
    fn module_folder(&self, path: &str) -> String {
        match file_name(path) {
            "lib.rs" | "main.rs" | "mod.rs" | "build.rs" => parent(path).to_owned(),
            // Each of these is a crate of its own.
            _ if is_target(path) => parent(path).to_owned(),
            // By custom, `pay_tests.rs` is the module `tests` of `pay.rs`.
            name => match name.strip_suffix("_tests.rs").or_else(|| name.strip_suffix("_test.rs")) {
                Some(stem) if self.all.contains(&beside(path, &format!("{stem}.rs"))) => {
                    format!("{}/tests", beside(path, stem))
                }
                _ => path.trim_end_matches(".rs").to_owned(),
            },
        }
    }

    fn rust_module(&self, base: &str, name: &str) -> Option<String> {
        let path = if base.is_empty() { name.to_owned() } else { format!("{base}/{name}") };
        self.known(&format!("{path}.rs"))
            .or_else(|| self.known(&format!("{path}/mod.rs")))
    }

    /// The deepest module that `names` lead to from `base`, or else the one that holds `base`.
    fn descend(&self, mut base: String, names: &[&str], holder: Option<String>) -> Option<String> {
        let mut found = holder;
        for name in names {
            let Some(module) = self.rust_module(&base, name) else { break };
            found = Some(module);
            base = if base.is_empty() { (*name).to_owned() } else { format!("{base}/{name}") };
        }
        found
    }

    /// The file of the module whose children are in `folder`.
    /// `path` is the one that asks.
    fn holder(&self, folder: &str, path: &str) -> Option<String> {
        let at = |name: &str| self.known(&if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") });
        match (at("lib.rs"), at("main.rs")) {
            (Some(lib), Some(main)) => {
                if path == lib || path == main {
                    return Some(path.to_owned());
                }
                let inside = path.strip_prefix(folder)?.trim_start_matches('/');
                let module = inside.split('/').next()?.trim_end_matches(".rs");
                let [in_lib, in_main] = self.names.shared.get(folder)?;
                match (in_lib.contains(module), in_main.contains(module)) {
                    (true, false) => Some(lib),
                    (false, true) => Some(main),
                    // The module may belong to either.
                    _ => None,
                }
            }
            (Some(root), None) | (None, Some(root)) => Some(root),
            (None, None) if folder.is_empty() => None,
            (None, None) => at("mod.rs").or_else(|| self.known(&format!("{folder}.rs"))),
        }
    }

    /// The file a Rust path leads to. `inside` are the modules written in the file itself around it.
    /// `declared` are the modules it says it has.
    fn rust_path(&self, path: &str, inside: &[&str], declared: &HashSet<&str>, segments: &[&str]) -> Option<String> {
        let (first, rest) = segments.split_first()?;
        let mut inside = inside.to_vec();
        let nested = |folder: String, inside: &[&str]| {
            inside.iter().fold(folder, |folder, name| if folder.is_empty() { (*name).to_owned() } else { format!("{folder}/{name}") })
        };
        match *first {
            "crate" => {
                let folder = crate_folder(path)?;
                let holder = self.holder(&folder, path);
                self.descend(folder, rest, holder)
            }
            "self" => self.descend(nested(self.module_folder(path), &inside), rest, None),
            "super" => {
                let ups = 1 + rest.iter().take_while(|name| **name == "super").count();
                let out = ups.saturating_sub(inside.len());
                inside.truncate(inside.len().saturating_sub(ups));
                let mut folder = self.module_folder(path);
                for _ in 0..out {
                    folder = parent(&folder).to_owned();
                }
                let holder = if out > 0 { self.holder(&folder, path) } else { None };
                self.descend(nested(folder, &inside), &rest[ups - 1..], holder)
            }
            name => {
                if declared.contains(name) {
                    return self.descend(nested(self.module_folder(path), &inside), segments, None);
                }
                let by_folder = || {
                    self.unique(&format!("{}/src/lib.rs", name.replace('_', "-")))
                        .or_else(|| self.unique(&format!("{name}/src/lib.rs")))
                        // Its own settings give that crate another name.
                        .filter(|root| !self.names.crates.values().any(|known| known == root))
                };
                let root = self.names.crates.get(name).cloned().or_else(by_folder)?;
                self.descend(parent(&root).to_owned(), rest, Some(root.clone()))
            }
        }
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
        // Inside a package, `import json` is not the `json.py` next to it: names start above the packages.
        let above = std::iter::successors(Some(folder), |folder| (!folder.is_empty()).then(|| parent(folder)));
        above
            .filter(|folder| !self.all.contains(&within(folder, "__init__.py")))
            .find_map(|folder| find(folder).or_else(|| find(&within(folder, "src"))))
            .or_else(|| name.contains('/').then(|| self.unique(&format!("{name}.py"))).flatten())
            .or_else(|| self.unique(&format!("src/{name}/__init__.py")))
    }

    /// Every project file that `text`, the content of `path`, refers to.
    pub fn links(&self, path: &str, text: &str) -> Vec<String> {
        let folder = parent(path);
        let end = extension(path);
        let document = matches!(end, "md" | "mdx" | "markdown" | "txt" | "rst");
        let mut found = BTreeSet::new();
        // Rust and Python have their own imports; the rest would only be sample text in a string.
        if !matches!(end, "rs" | "py" | "pyi" | "go") {
            for reference in QUOTED.captures_iter(text) {
                found.extend(self.module(folder, &reference[1]));
            }
        }
        if matches!(end, "css" | "scss" | "sass" | "less" | "html" | "vue" | "svelte") {
            for reference in CSS_URL.captures_iter(text) {
                let Some(target) = reference.get(1).or_else(|| reference.get(2)).map(|target| target.as_str()) else { continue };
                // A style sheet looks beside itself first, and Sass writes `_name.scss` as `name`.
                let near = join(folder, target).filter(|_| !target.starts_with('/')).and_then(|path| {
                    self.known(&path)
                        .or_else(|| ["scss", "sass", "css"].iter().find_map(|end| self.known(&format!("{path}.{end}"))))
                        .or_else(|| ["scss", "sass"].iter().find_map(|end| self.known(&beside(&path, &format!("_{}.{end}", file_name(&path))))))
                });
                found.extend(near.or_else(|| self.module(folder, target)));
            }
        }
        if document {
            for reference in MARKDOWN.captures_iter(text) {
                let target = reference[1].split(['#', '?']).next().unwrap_or_default();
                // A target such as LICENSE has neither a folder nor an extension.
                let whole = || join(folder, target).and_then(|path| self.known(&path));
                found.extend(self.module(folder, &reference[1]).or_else(whole));
            }
        }
        self.mentions(path, text, document, &mut found);
        match end {
            "rs" => self.rust(path, text, &mut found),
            "py" | "pyi" => {
                for import in PYTHON.captures_iter(&mask::python(text)) {
                    let names = |at: usize| {
                        let names = import.get(at).map_or("", |names| names.as_str());
                        let lines = names.lines().map(|line| line.split('#').next().unwrap_or_default());
                        lines
                            .flat_map(|line| line.trim_end_matches('\\').split(','))
                            .filter_map(|name| name.split_whitespace().next().map(str::to_owned))
                            .collect::<Vec<_>>()
                    };
                    if let Some(module) = import.get(1).map(|module| module.as_str()) {
                        let separator = if module.ends_with('.') { "" } else { "." };
                        found.extend(self.python(folder, module).filter(|_| !module.ends_with('.')));
                        for name in names(2).into_iter().chain(names(3)) {
                            found.extend(self.python(folder, &format!("{module}{separator}{name}")));
                        }
                    } else {
                        for name in names(4) {
                            found.extend(self.python(folder, &name));
                        }
                    }
                }
            }
            "go" => {
                for import in GO_IMPORT.captures_iter(text) {
                    let Some(list) = import.get(1).or_else(|| import.get(2)) else { continue };
                    for path in GO_PATH.captures_iter(list.as_str()) {
                        found.extend(self.go(&path[1]));
                    }
                }
            }
            "java" | "kt" | "scala" => {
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
        let folder = parent(path);
        for file in RUST_FILE.captures_iter(text) {
            if !in_comment(text, file.get(0).map_or(0, |all| all.start()), "rs") {
                found.extend(join(folder, &file[1]).and_then(|path| self.known(&path)));
            }
        }
        let code = mask::rust(text);
        let code = code.as_str();
        let mut blocks: Vec<(usize, usize, &str)> = Vec::new();
        for module in RUST_MOD.captures_iter(code) {
            let (name, open) = (module.get(1).map_or("", |name| name.as_str()), module.get(2).map_or(0, |open| open.start()));
            if &module[2] == "{" {
                blocks.push((open, block_end(code, open), name));
            }
        }
        let inside = |at: usize| -> Vec<&str> {
            blocks.iter().filter(|(from, to, _)| (*from..*to).contains(&at)).map(|(_, _, name)| *name).collect()
        };
        let mut declared = HashSet::new();
        for module in RUST_MOD.captures_iter(code).filter(|module| &module[2] == ";") {
            declared.extend(module.get(1).map(|name| name.as_str()));
            let around = inside(module.get(1).map_or(0, |name| name.start()));
            let base = around.iter().fold(self.module_folder(path), |base, name| if base.is_empty() { (*name).to_owned() } else { format!("{base}/{name}") });
            found.extend(self.rust_module(&base, &module[1]));
        }
        // Names that a `use` or a module in this file gives a meaning to are not other crates.
        let mut bound: HashSet<&str> = blocks.iter().map(|(_, _, name)| *name).collect();
        let mut uses = Vec::new();
        let mut open_parent = false;
        for import in RUST_USE.captures_iter(code) {
            let Some(tree) = import.get(1) else { continue };
            let around = inside(tree.start());
            let mut paths = Vec::new();
            expand(tree.as_str(), &mut Vec::new(), &mut paths);
            for (segments, name) in paths {
                open_parent |= name == "*" && segments == ["super", "*"] && around.is_empty();
                found.extend(self.rust_path(path, &around, &declared, &segments));
                // `use store;` or `use store::{self}` keeps the name as it was.
                if segments.len() > 1 {
                    bound.insert(name);
                }
            }
            uses.push(tree.range());
        }
        let mut seen = HashSet::new();
        for inline in RUST_PATH.captures_iter(code) {
            let Some(inline) = inline.get(1) else { continue };
            let after = uses.partition_point(|import| import.end <= inline.start());
            if uses.get(after).is_some_and(|import| import.contains(&inline.start())) {
                continue;
            }
            let mut segments: Vec<&str> = inline.as_str().split("::").collect();
            let around = inside(inline.start());
            if bound.contains(segments[0]) || !seen.insert((inline.as_str(), around.len())) {
                continue;
            }
            // The last name is a function, a type or a value, even when a module is called the same.
            segments.pop();
            let sibling = || {
                let folder = self.module_folder(path);
                open_parent.then(|| self.descend(parent(&folder).to_owned(), &segments, None)).flatten()
            };
            found.extend(sibling().or_else(|| self.rust_path(path, &around, &declared, &segments)));
        }
    }
}

/// A path as written in a program, and what is known of what comes before it.
struct Mention<'a> {
    text: &'a str,
    /// It comes after a variable or a placeholder, as in `${root}/docs/a.md` or `<name>/README.md`.
    follows_value: bool,
}

impl<'a> Mention<'a> {
    fn read(whole: &str, start: usize, text: &'a str) -> Self {
        let before = &whole.as_bytes()[..start];
        let last = before.last().copied().unwrap_or(b' ');
        if last == b'$'
            && let Some((_, rest)) = text.split_once('/')
        {
            return Self { text: rest, follows_value: true };
        }
        let joined = matches!(last, b'"' | b'\'' | b'`')
            && text.starts_with('/')
            && {
                let before = before[..before.len() - 1].trim_ascii_end();
                // `__dirname + "/x"`, `"$(dirname "$0")"/x`, `concat!(env!("DIR"), "/x")`.
                before.ends_with(b"+") || before.ends_with(b")") || before.ends_with(b"),")
            };
        Self { text, follows_value: joined || matches!(last, b'}' | b'>' | b')' | b'*' | b'%' | b']') }
    }
}

/// The paths of a `use`, each with the name it brings in.
fn expand<'a>(tree: &'a str, prefix: &mut Vec<&'a str>, out: &mut Vec<(Vec<&'a str>, &'a str)>) {
    let mut depth = 0;
    let mut start = 0;
    let mut parts = Vec::new();
    for (at, letter) in tree.char_indices() {
        match letter {
            '{' => depth += 1,
            '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&tree[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&tree[start..]);
    for part in parts.into_iter().map(str::trim).filter(|part| !part.is_empty()) {
        let kept = prefix.len();
        if let Some((path, group)) = part.split_once('{') {
            prefix.extend(path.split("::").map(str::trim).filter(|name| !name.is_empty()));
            expand(group.trim_end().strip_suffix('}').unwrap_or(group), prefix, out);
        } else {
            let (path, alias) = part.split_once(" as ").map_or((part, None), |(path, alias)| (path, Some(alias.trim())));
            prefix.extend(path.split("::").map(str::trim).filter(|name| !name.is_empty()));
            if kept > 0 && prefix.last() == Some(&"self") {
                prefix.pop();
            }
            if let Some(name) = prefix.last() {
                out.push((prefix.clone(), alias.unwrap_or(name)));
            }
        }
        prefix.truncate(kept);
    }
}

fn block_end(code: &str, open: usize) -> usize {
    let mut depth = 0;
    for (at, byte) in code.bytes().enumerate().skip(open) {
        match byte {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => continue,
        }
        if depth == 0 {
            return at;
        }
    }
    code.len()
}

/// Whether the text at `at` is in a comment, as far as the text just before it tells.
fn in_comment(text: &str, at: usize, extension: &str) -> bool {
    const FAR: usize = 1000;
    let before = &text.as_bytes()[at.saturating_sub(FAR)..at];
    let line = match before.iter().rposition(|byte| *byte == b'\n') {
        Some(newline) => &before[newline + 1..],
        None if at > FAR => return false,
        None => before,
    };
    let start = line.trim_ascii_start();
    let has = |mark: &[u8]| line.windows(mark.len()).any(|part| part == mark);
    match extension {
        "py" | "pyi" | "rb" | "sh" | "bash" | "zsh" | "yml" | "yaml" | "toml" => start.starts_with(b"#") || has(b" # "),
        "sql" | "lua" => start.starts_with(b"--"),
        "html" | "xml" | "svg" | "vue" | "svelte" => start.starts_with(b"<!--"),
        _ => {
            let last = |mark: &[u8]| before.windows(mark.len()).rposition(|part| part == mark);
            let block = last(b" /*").max(last(b"\n/*")).or_else(|| before.starts_with(b"/*").then_some(0));
            [&b"//"[..], b"* "].iter().any(|mark| start.starts_with(mark))
                || has(b" // ")
                || block.is_some_and(|open| last(b"*/").is_none_or(|close| close < open))
        }
    }
}

/// Whether the string at `at` is given to a function that opens a file or builds its path, as in
/// `read('a.js')` or `join(root, 'a.js')`.
fn is_opened(text: &str, at: usize) -> bool {
    let before = &text.as_bytes()[at.saturating_sub(120)..at];
    let line = before.rsplit(|byte| *byte == b'\n').next().unwrap_or_default();
    if !matches!(line.last(), Some(b'"' | b'\'' | b'`')) {
        return false;
    }
    let mut depth = 0;
    let open = line.iter().rposition(|byte| {
        match byte {
            b')' => depth += 1,
            b'(' if depth == 0 => return true,
            b'(' => depth -= 1,
            _ => {}
        }
        false
    });
    let Some(open) = open else { return false };
    let name = line[..open].rsplit(|byte| !byte.is_ascii_alphanumeric() && *byte != b'_').next().unwrap_or_default();
    let name = String::from_utf8_lossy(name).to_lowercase();
    ["read", "open", "join", "path", "resolve", "load", "fetch"].iter().any(|verb| name.contains(verb))
}

/// Whether the text just before `at` says that a path starts at the root, as in `join(root, 'a.md')`.
fn from_root(text: &str, at: usize) -> bool {
    let before = text.as_bytes()[at.saturating_sub(40)..at].trim_ascii_end();
    let before = before.strip_suffix(b"\"").or_else(|| before.strip_suffix(b"'")).or_else(|| before.strip_suffix(b"`"));
    before
        .and_then(|before| before.trim_ascii_end().strip_suffix(b","))
        .is_some_and(|before| before.len() >= 4 && before[before.len() - 4..].eq_ignore_ascii_case(b"root"))
}

/// A bare name is enough for a file close to the document or to the root. For one deep in another part
/// of the project, the document also has to name one of its folders: many projects have an `install.sh`.
fn is_placed(file: &str, folder: &str, text: &str) -> bool {
    let home = parent(file);
    let top = |path: &str| path.split('/').next().unwrap_or_default().to_owned();
    if home.matches('/').count() < 1 || (!folder.is_empty() && top(folder) == top(home)) {
        return true;
    }
    names_folder(text, home)
}

/// Whether `text` has, as a whole word, the name of one of the folders in `path`.
fn names_folder(text: &str, path: &str) -> bool {
    let edge = |byte: Option<&u8>| byte.is_none_or(|byte| !byte.is_ascii_alphanumeric() && !matches!(byte, b'_' | b'-'));
    let bytes = text.as_bytes();
    path.split('/').filter(|name| !name.is_empty()).any(|name| {
        text.match_indices(name)
            .any(|(at, _)| edge(at.checked_sub(1).and_then(|before| bytes.get(before))) && edge(bytes.get(at + name.len())))
    })
}

/// Tells `src/a.ts` from `width/scale.x`.
fn looks_like_file(text: &str) -> bool {
    let end = extension(text);
    // A route of a site, a system folder or an agent's settings says nothing about sample files.
    text.contains('/') && !text.starts_with('/') && (!text.starts_with('.') || text.starts_with("./") || text.starts_with("../"))
        && (EXTENSIONS.contains(&end) || QUOTING.contains(&end) || matches!(end, "txt" | "toml" | "yml" | "yaml" | "sh" | "html" | "sql"))
}

fn extension(path: &str) -> &str {
    file_name(path).rsplit_once('.').map_or("", |(_, end)| end)
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The path of `name` in the folder of `path`.
fn beside(path: &str, name: &str) -> String {
    match parent(path) {
        "" => name.to_owned(),
        folder => format!("{folder}/{name}"),
    }
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// Whether Cargo builds the file by itself: a test, an example, a benchmark or one of several programs.
fn is_target(path: &str) -> bool {
    let folder = parent(path);
    folder.ends_with("src/bin")
        || matches!(file_name(folder), "tests" | "examples" | "benches") && !format!("/{folder}").contains("/src/")
}

fn crate_folder(path: &str) -> Option<String> {
    if is_target(path) {
        return None;
    }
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

    #[test]
    fn python_imports_over_several_lines() {
        let files = ["src/app/a.py", "src/app/b.py", "src/app/c.py", "src/app/d.py", "tests/t.py"];
        let text = "from app import (\n    a,  # first\n    b as other,\n)\nfrom app.c import (\n  run\n)\nfrom app import \\\n    d\n";
        assert_eq!(links(&files, "tests/t.py", text), ["src/app/a.py", "src/app/b.py", "src/app/c.py", "src/app/d.py"]);
        assert_eq!(links(&files, "tests/t.py", "TEXT = '''\nimport app.a\n'''\nimport app.b\n"), ["src/app/b.py"]);
    }

    const RUST: &[&str] = &[
        "crates/app/src/lib.rs", "crates/app/src/pay.rs", "crates/app/src/pay/card.rs", "crates/app/src/pay_tests.rs",
        "crates/app/src/store.rs", "crates/app/tests/app.rs", "crates/app/tests/common/mod.rs",
        "crates/index/src/lib.rs", "crates/index/src/scan.rs", "crates/store/src/lib.rs", "crates/log-file/src/lib.rs",
    ];

    fn rust(path: &str, text: &str) -> Vec<String> {
        links(RUST, path, text)
    }

    #[test]
    fn rust_paths_without_a_use() {
        assert_eq!(rust("crates/app/src/pay.rs", "fn a() { index::sync(); log_file::open()?; }"), ["crates/index/src/lib.rs", "crates/log-file/src/lib.rs"]);
        assert_eq!(rust("crates/app/src/pay.rs", "fn a() -> index::scan::Walk { b(crate::store::x()) }"), ["crates/app/src/store.rs", "crates/index/src/scan.rs"]);
        assert_eq!(rust("crates/app/src/pay.rs", "fn a() { crate::run() }"), ["crates/app/src/lib.rs"]);
        assert_eq!(rust("crates/app/src/pay/card.rs", "fn a() { super::total(); super::super::run() }"), ["crates/app/src/lib.rs", "crates/app/src/pay.rs"]);
        // A function called like a module.
        assert_eq!(rust("crates/app/src/pay.rs", "fn a() { index::scan() }"), ["crates/index/src/lib.rs"]);
    }

    #[test]
    fn rust_names_that_are_not_another_crate() {
        for text in [
            "fn a() { std::fs::read(x); serde::de(); Index::Store; Store::index::x(); x.index::<u8>() }",
            "mod index { pub fn sync() {} }\nfn a() { index::sync() }",
            "use tantivy::index;\nfn a() { index::sync() }",
            "use tantivy::{index as store};\nfn a() { store::sync() }",
            "// index::sync()\n/* store::x() */ fn a() { b(\"index::sync()\", r#\"\nuse store::Store;\n\"#) }",
            "mod tests { use super::*; fn a() { super::total() } }",
        ] {
            assert!(rust("crates/app/src/pay.rs", text).is_empty(), "{text}: {:?}", rust("crates/app/src/pay.rs", text));
        }
        // The module of this crate, not the crate with the same name.
        assert_eq!(rust("crates/app/src/lib.rs", "mod store;\nfn a() { store::x() }"), ["crates/app/src/store.rs"]);
        assert_eq!(rust("crates/app/src/pay.rs", "use super::*;\nfn a() { store::x() }"), ["crates/app/src/lib.rs", "crates/app/src/store.rs"]);
        // Two crate roots in one folder: it is not known which one is meant.
        assert!(links(&["src/lib.rs", "src/main.rs", "src/a.rs"], "src/a.rs", "use crate::X;").is_empty());
    }

    #[test]
    fn rust_tests_and_nested_groups() {
        assert_eq!(rust("crates/app/tests/app.rs", "mod common;\nuse app::{pay::{card::{A, B}, C}, D};"), [
            "crates/app/src/lib.rs", "crates/app/src/pay.rs", "crates/app/src/pay/card.rs", "crates/app/tests/common/mod.rs",
        ]);
        assert_eq!(rust("crates/app/src/pay_tests.rs", "use super::*;"), ["crates/app/src/pay.rs"]);
        assert_eq!(rust("crates/app/src/pay.rs", "#[path = \"pay_tests.rs\"]\nmod tests;"), ["crates/app/src/pay_tests.rs"]);
    }

    #[test]
    fn markdown_targets_without_an_extension() {
        let files = ["README.md", "LICENSE", "docs/a.md", "docs/NOTICE"];
        assert_eq!(links(&files, "README.md", "[MPL](LICENSE), [run](build) and [n](docs/NOTICE)"), ["LICENSE", "docs/NOTICE"]);
        assert_eq!(links(&files, "docs/a.md", "[n](NOTICE#top) and [l]\n\n[l]: ../LICENSE"), ["LICENSE", "docs/NOTICE"]);
    }

    #[test]
    fn a_path_that_is_not_here_is_not_another_file() {
        let files = ["README.md", "app/README.md", "src/new/safety.py", "kit/shell/templates/install.sh", "tests/test_a.py", "x/src/lib.rs"];
        let plan = "Create `src/old/safety.py`, then test `safety.py` with tests/test_a.py.";
        assert_eq!(links(&files, "docs/plan.md", plan), ["tests/test_a.py"]);
        assert_eq!(links(&files, "docs/plan.md", "In `new`, `safety.py` filters."), ["src/new/safety.py"]);
        assert!(links(&files, "docs/plan.md", "They ship an `install.sh`. See https://a.com/src/new/safety.py").is_empty());
        assert_eq!(links(&files, "kit/README.md", "Copy `install.sh`."), ["kit/shell/templates/install.sh"]);
        assert!(links(&files, "tools/a.rs", "format!(\"{}/src/lib.rs\", name)").is_empty());
        assert!(links(&files, "app/a.py", "f'{package}/x/README.md', '/README.md'").is_empty());
    }

    #[test]
    fn sample_paths_in_a_program_are_not_links() {
        let files = [".github/workflows/ci.yml", "src/main.rs", "ui/test/data.js", "tests/scan.rs", "scripts/install.sh", "README.md", "src/a.txt"];
        let sample = "project(&[(\".github/workflows/ci.yml\", \"\"), (\"src/b.rs\", \"\"), (\"src/c.rs\", \"\"), (\"docs/d.md\", \"\")])";
        assert!(links(&files, "tests/scan.rs", sample).is_empty());
        // The same path alone, in a comment, in an include or climbing from the file is meant.
        assert_eq!(links(&files, "tests/scan.rs", "run(\".github/workflows/ci.yml\")"), [".github/workflows/ci.yml"]);
        let meant = format!("{sample}\n// As in src/main.rs.\ninclude_str!(\"../src/a.txt\");");
        assert_eq!(links(&files, "tests/scan.rs", &meant), ["src/a.txt", "src/main.rs"]);
        let script = "const all = ['src/b.ts', 'src/c.ts', 'src/d.ts']\nread(join(UI, 'test/data.js')); copy(join(root, 'README.md')); // from ui";
        assert_eq!(links(&files, "tools/run.mjs", script), ["README.md", "ui/test/data.js"]);
        // Output and routes are not another project.
        let build = "const from = {a: 'dist/a.js', b: 'dist/b.js', c: '/x/c.js', d: 'dist/d.js', e: 'scripts/install.sh'}";
        assert_eq!(links(&files, "tools/run.mjs", build), ["scripts/install.sh"]);
        assert_eq!(links(&files, "tools/run.mjs", "open(`http://localhost:${port}/data.js`) // ui/test"), ["ui/test/data.js"]);
        assert!(links(&files, "tools/run.mjs", "open(`${folder}/data.js`)").is_empty());
    }

    #[test]
    fn odd_text_does_no_harm() {
        for text in ["use {{{", "use a::{b", "mod x {", "//ñ a/b.rs", "\u{1F600}'a/b.rs", "](", "use ;", "}a/b.rs", "$/a/b.rs", "super::x", "use super::super::super::x;"] {
            for path in ["b.rs", "a.md", "a.py", "a.js"] {
                links(&["a/b.rs", "b.rs", "lib.rs"], path, text);
            }
        }
        let long = format!("{}\"src/x.rs\"", "'a/b.rs', ".repeat(20_000));
        links(&["a/b.rs"], "a.js", &long);
    }
}
