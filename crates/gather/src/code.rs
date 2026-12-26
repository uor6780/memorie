//! Finds definitions by their shape, without parsing the language.

use regex::Regex;
use std::sync::LazyLock;

const MODIFIERS: &str = r"(?:(?:/\*[^*]*\*/|pub(?:\([^)]*\))?|export|default|declare|async|public|private|protected|internal|static|final|abstract|unsafe|override|open|data|sealed|const|extern(?:\s+\x22[^\x22]*\x22)?)\s+)*";
const KINDS: &str = r"(?:fn|def|class|function\*?|struct|interface|type|enum|trait|union|func(?:\s*\([^)]*\))?|fun|mod|module|namespace|object|record|protocol|extension|macro_rules!)";

/// Some editors put it before the first line.
const BOM: char = '\u{feff}';

static DEFINITION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"^(?:\s*{MODIFIERS}(?:{KINDS}\s+[\w$]|impl\b)|{MODIFIERS}(?:const|let|var|static|val)\s+[\w$]|(?i:create)\s+\w+|[A-Za-z_]\w*\s*\(\)\s*\{{)"
    ))
    .expect("valid pattern")
});
/// Methods of a class in languages that use no keyword for them.
static METHOD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s+(?:[\w$<>\[\],.?@#]+\s+)*[\w$#]+\s*(?:<[^>]*>)?\([^;]*\)?[^;=]*\{\s*$").expect("valid pattern")
});
static STATEMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:\}|if|else|for|while|switch|catch|return|do|try|with|match|loop|await|throw|new|describe|it|test)\b|=>|^\s*\}").expect("valid pattern")
});
/// `KEY = (event) => {` inside a class.
static ARROW: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s+(?:(?:public|private|protected|static|readonly|override)\s+)*[\w$#]+\s*(?::[^=]+)?=\s*(?:async\s*)?(?:\([^)]*\)|[\w$]+)\s*(?::[^=]+)?=>\s*\{\s*$").expect("valid pattern"));
/// Swift writes marks before the keyword, and some members have none.
static SWIFT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"^\s*(?:@\w+(?:\([^)]*\))?\s+)*(?:(?:public|private|fileprivate|internal|open|final|static|class|override|mutating|nonmutating|nonisolated|convenience|required|lazy|weak|indirect)(?:\(\w+\))?\s+)*",
        r"(?:(?:func|class|struct|enum|protocol|extension|actor|typealias|macro)\s+[\w`]|init[?!]?\s*[(<]|deinit\b|subscript\s*[(<]|var\s+\w+\s*:[^={]+\{)|^(?:let|var)\s+\w",
    ))
    .expect("valid pattern")
});
/// Settings of a module, which Python writes in capitals.
static PYTHON_CONSTANT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z_][A-Z0-9_]*\s*(?::[^=]+)?=[^=]").expect("valid pattern"));
static LANDMARK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)<(?:head|body|header|main|nav|section|article|aside|footer|form|dialog|template|script|style|title|h[1-6])\b|<[a-z][\w-]*\s[^>]*\bid=").expect("valid pattern")
});
/// What opens a rule written over several lines, a condition around rules, or a comment that starts a section.
static RULE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(?:@[\w-]+[^;]*\{|[^\s@/*{};][^{};]*\{\s*$)|^/\*").expect("valid pattern"));
static LOCAL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(?:const|let|var|val|static)\s").expect("valid pattern"));
static HEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#{1,6}\s").expect("valid pattern"));
static SETTING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^(?:\[|[\w"'.-]+\s*:|  "[^"]+"\s*:)"#).expect("valid pattern"));

fn extension(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path).rsplit_once('.').map_or("", |(_, extension)| extension)
}

fn has_bare_methods(path: &str) -> bool {
    matches!(
        extension(path),
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "mts" | "java" | "cs" | "cpp" | "cc" | "c" | "h" | "hpp" | "php" | "dart" | "vue" | "svelte"
    )
}

/// Numbers of the lines that open a definition, a heading or a section.
pub fn outline(path: &str, lines: &[String]) -> Vec<usize> {
    let bare = has_bare_methods(path);
    let mut fenced = false;
    let is_entry = |line: &String| match extension(path) {
        "md" | "mdx" | "markdown" => {
            fenced ^= line.trim_start().starts_with("```");
            !fenced && HEADING.is_match(line)
        }
        "toml" | "yaml" | "yml" | "json" | "ini" => SETTING.is_match(line),
        "css" | "scss" | "less" => RULE.is_match(line),
        "html" | "htm" => LANDMARK.is_match(line) || DEFINITION.is_match(line),
        "vue" | "svelte" | "astro" if LANDMARK.is_match(line) => true,
        "swift" => SWIFT.is_match(line),
        "py" | "pyi" if PYTHON_CONSTANT.is_match(line) => true,
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "mts" if ARROW.is_match(line) && !LOCAL.is_match(line) => true,
        _ => DEFINITION.is_match(line.trim_start_matches(BOM)) || bare && METHOD.is_match(line) && !STATEMENT.is_match(line),
    };
    lines.iter().map(is_entry).enumerate().filter(|(_, is_entry)| *is_entry).map(|(at, _)| at + 1).collect()
}

/// A definition with the comment that explains it, up to the next one.
pub struct Part {
    pub first: usize,
    /// The line that opens it.
    pub header: usize,
    pub last: usize,
}

pub fn parts(path: &str, lines: &[String]) -> Vec<Part> {
    let headers = definitions(path, lines);
    // In a document a line of code may look like a comment.
    let is_text = matches!(extension(path), "md" | "mdx" | "markdown" | "toml" | "yaml" | "yml" | "json" | "ini");
    let firsts: Vec<usize> = headers.iter().map(|header| if is_text { *header } else { start(lines, header - 1) + 1 }).collect();
    headers.iter().enumerate().map(|(at, header)| {
        let mut last = firsts.get(at + 1).map_or(lines.len(), |next| next - 1).max(*header);
        while last > *header && lines[last - 1].trim().is_empty() {
            last -= 1;
        }
        Part { first: firsts[at], header: *header, last }
    }).collect()
}

/// The same without the landmarks of pages and style sheets. In 4 runs of a change to a long style sheet, giving its
/// sections with the request took as many tokens as leaving the agent to look, and cost 8% more.
pub fn definitions(path: &str, lines: &[String]) -> Vec<usize> {
    let mut found = outline(path, lines);
    if matches!(extension(path), "css" | "scss" | "less" | "html" | "htm") {
        found.retain(|at| DEFINITION.is_match(lines[at - 1].trim_start_matches(BOM)));
    }
    found
}

/// Where a definition is.
pub struct Place {
    pub path: String,
    pub first: usize,
    pub last: usize,
    /// It belongs to the owner asked for, or none was.
    pub is_owned: bool,
    /// A variable inside a function.
    pub is_local: bool,
}

pub struct Symbol {
    name: String,
    owner: Option<Regex>,
    keyword: Regex,
    method: Regex,
}

impl Symbol {
    pub fn new(asked: &str) -> Option<Self> {
        let asked = asked.trim().trim_end_matches("()");
        let (owner, name) = match asked.rsplit_once("::").or_else(|| asked.rsplit_once('.')) {
            Some((owner, name)) => (owner.rsplit([':', '.']).next(), name),
            None => (None, asked),
        };
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '#' | '!')) {
            return None;
        }
        let word = regex::escape(name);
        Some(Self {
            name: name.to_owned(),
            owner: owner.and_then(|owner| Regex::new(&format!(r"\b{}\b", regex::escape(owner))).ok()),
            keyword: Regex::new(&format!(
                r"^\s*{MODIFIERS}(?:{KINDS}|const|let(?:\s+mut)?|var|static(?:\s+mut)?|val)\s+{word}(?:[^\w$]|$)|^{word}\s*(?::[^=]+)?=[^=]|^(?i:create)\s.*\b{word}\b|^{word}\s*\(\)\s*\{{"
            ))
            .ok()?,
            method: Regex::new(&format!(r"^\s*(?:[\w$<>\[\],.?@]+\s+)*{word}\s*(?:<[^>]*>)?\([^;]*$")).ok()?,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Every definition in the file.
    pub fn find(&self, path: &str, lines: &[String]) -> Vec<Place> {
        let bare = has_bare_methods(path);
        let mut found = Vec::new();
        for (at, line) in lines.iter().enumerate() {
            let is_method = bare
                && METHOD.is_match(line)
                && self.method.is_match(line)
                && !STATEMENT.is_match(line);
            if !line.contains(&self.name) || !(self.keyword.is_match(line.trim_start_matches(BOM)) || is_method) {
                continue;
            }
            let is_owned = self.owner.as_ref().is_none_or(|owner| {
                lines[..at]
                    .iter()
                    .rev()
                    .find(|above| indent(above) < indent(line) && opens_block(above))
                    .is_some_and(|above| owner.is_match(named_part(above)))
                    || line.strip_prefix("func (").and_then(|rest| rest.split_once(')')).is_some_and(|(receiver, _)| owner.is_match(receiver))
                    // The owner may be a module or a package, which only the path names.
                    || indent(line) == 0 && path.split(['/', '.']).any(|part| owner.find(part).is_some_and(|name| name.as_str() == part))
            });
            found.push(Place {
                path: path.to_owned(),
                first: start(lines, at) + 1,
                last: end(path, lines, at) + 1,
                is_owned,
                is_local: indent(line) > 0 && LOCAL.is_match(line),
            });
        }
        found
    }
}

/// Not text of a long string, nor the brace of a header written over several lines.
fn opens_block(line: &str) -> bool {
    let text = line.trim();
    text.len() > 1 && (DEFINITION.is_match(line) || text.ends_with(['{', ':', '(']))
}

/// A class header without its parents, which own other methods with the same name.
fn named_part(line: &str) -> &str {
    static PARENTS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b(?:class|interface|object)\s+[\w$]+").expect("valid pattern"));
    PARENTS.find(line).map_or(line, |found| found.as_str())
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// Takes in the comments and attributes right above.
fn start(lines: &[String], at: usize) -> usize {
    let mut first = at;
    while first > 0 {
        let above = lines[first - 1].trim_start();
        let belongs = ["///", "//", "#[", "@", "/**", "/*", "* ", "*/", "# "].iter().any(|mark| above.starts_with(mark))
            || above == "*";
        if !belongs || indent(&lines[first - 1]).abs_diff(indent(&lines[at])) > 1 {
            break;
        }
        first -= 1;
    }
    first
}

/// Marks that join a line to the one before, or to the next.
const CHAINED: [char; 6] = ['.', '&', '|', '?', ':', '>'];
const UNFINISHED: [char; 3] = ['=', '&', '|'];

fn end(path: &str, lines: &[String], at: usize) -> usize {
    match extension(path) {
        "py" | "pyi" | "gd" | "nim" => by_indent(lines, at),
        "rb" | "ex" | "exs" | "lua" => by_mark(lines, at, "end"),
        _ => match by_brackets(lines, at) {
            Some(end)
                if end == at
                    || indent(&lines[end]) == indent(&lines[at])
                    || lines[end].trim_start().starts_with(CHAINED)
                    || lines[end - 1].trim_end().ends_with(UNFINISHED) =>
            {
                end
            }
            _ => by_mark(lines, at, "}"),
        },
    }
}

fn by_indent(lines: &[String], at: usize) -> usize {
    // A quote that never ends was not one.
    indented(lines, at, true).or_else(|| indented(lines, at, false)).unwrap_or(at)
}

/// The text of a long string and the comments may stand further left than the code around them.
fn indented(lines: &[String], at: usize, long_strings: bool) -> Option<usize> {
    let mut last = at;
    let mut open = None;
    for (next, line) in lines.iter().enumerate().skip(at) {
        let is_text = open.is_some();
        if long_strings {
            open = open_string(line, open);
        }
        if is_text {
            last = next;
            continue;
        }
        if next == at || line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if indent(line) <= indent(&lines[at]) && !line.trim_start().starts_with([')', ']', '}']) {
            break;
        }
        last = next;
    }
    open.is_none().then_some(last)
}

/// The mark of the long string still open after this line.
fn open_string(line: &str, mut open: Option<&'static str>) -> Option<&'static str> {
    let mut rest = line;
    loop {
        let found = match open {
            Some(mark) => rest.find(mark).map(|at| (at, mark)),
            None => ["\"\"\"", "'''"].into_iter().filter_map(|mark| Some((rest.find(mark)?, mark))).min(),
        };
        let Some((at, mark)) = found else { return open };
        if open.is_none() {
            if rest[..at].contains('#') {
                return None;
            }
            // Quoted itself, as in `'"""'`.
            let after = &rest[at + mark.len()..];
            if let Some(quote) = rest[..at].chars().next_back().filter(|letter| matches!(letter, '"' | '\''))
                && after.starts_with(quote)
            {
                rest = after;
                continue;
            }
        }
        open = if open.is_some() { None } else { Some(mark) };
        rest = &rest[at + mark.len()..];
    }
}

fn by_mark(lines: &[String], at: usize, mark: &str) -> usize {
    (at + 1..lines.len())
        .find(|next| indent(&lines[*next]) == indent(&lines[at]) && lines[*next].trim_start().starts_with(mark))
        .unwrap_or_else(|| by_indent(lines, at))
}

/// The line where every bracket is closed again. Strings and comments do not count.
fn by_brackets(lines: &[String], at: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut finished = false;
    // What closes the string or comment the text is in.
    let mut inside: Option<String> = None;
    for (number, line) in lines.iter().enumerate().skip(at) {
        let mut rest = line.as_str();
        while let Some(letter) = rest.chars().next() {
            if let Some(close) = &inside {
                if let Some(after) = rest.strip_prefix(close.as_str()) {
                    rest = after;
                    inside = None;
                } else {
                    let escaped = letter == '\\' && close.len() == 1;
                    let mut letters = rest.chars();
                    letters.next();
                    if escaped {
                        letters.next();
                    }
                    rest = letters.as_str();
                }
                continue;
            }
            if rest.starts_with("//") {
                break;
            }
            if let Some(after) = rest.strip_prefix("/*") {
                (inside, rest) = (Some("*/".into()), after);
                continue;
            }
            if let Some(after) = rest.strip_prefix("r#") {
                let marks = 1 + after.len() - after.trim_start_matches('#').len();
                if let Some(after) = after.trim_start_matches('#').strip_prefix('"') {
                    (inside, rest) = (Some(format!("\"{}", "#".repeat(marks))), after);
                    continue;
                }
            }
            rest = &rest[letter.len_utf8()..];
            match letter {
                '"' | '`' => inside = Some(letter.to_string()),
                // A letter in quotes or a short string; a Rust lifetime has no second quote near.
                '\'' => {
                    let body = rest.strip_prefix('\\').map_or(rest, |escaped| escaped.get(1..).unwrap_or(""));
                    if let Some(close) = body.find('\'')
                        && !(body[..close].contains([',', '>', '&', '(', ' ']) && close > 1 && line.contains('<'))
                    {
                        rest = &body[close + 1..];
                    }
                }
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => {
                    depth = depth.checked_sub(1)?;
                    finished |= depth == 0 && letter == '}';
                }
                ';' if depth == 0 => finished = true,
                _ => {}
            }
        }
        if inside.is_some() || depth > 0 {
            continue;
        }
        let text = line.trim();
        if number > at && (text.starts_with("//") || text.starts_with("/*") && text.ends_with("*/")) {
            continue;
        }
        // Languages that need no mark at the end of a line.
        let next = lines[number + 1..].iter().find(|line| !line.trim().is_empty());
        if finished
            && !line.trim_end().ends_with(UNFINISHED)
            && next.is_none_or(|next| !next.trim_start().starts_with(CHAINED))
        {
            return Some(number);
        }
        let goes_on = line.trim_end().ends_with(['=', ',', '|', '&', '+', '>'])
            || next.is_some_and(|next| {
                indent(next) > indent(&lines[at])
                    || next.trim_start().starts_with(['{', ')'])
                    || next.trim_start().starts_with(CHAINED)
                    || next.trim_start().starts_with("where")
            });
        if !goes_on {
            return Some(number);
        }
    }
    None
}
