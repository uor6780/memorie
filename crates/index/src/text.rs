//! Turns the text of a file into chunks, search terms and a one-line summary.

use regex::Regex;
use std::{collections::HashSet, sync::LazyLock};

const MIN_LINES: usize = 24;
const TARGET_LINES: usize = 40;
const MAX_LINES: usize = 56;
const MAX_CHUNK_BYTES: usize = 8000;
const MAX_LINE_BYTES: usize = 2000;
const SUMMARY_CHARS: usize = 160;
const TITLE_CHARS: usize = 100;

static DEFINITION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^\s*(?:(?:pub(?:\([^)]*\))?|export|default|async|public|private|protected|internal|static|final|abstract|unsafe|override|open|data|sealed)\s+)*(?:fn|def|class|function\*?|struct|interface|type|enum|trait|impl|func|fun|module|namespace|object|record|protocol|extension|macro_rules!|const|CREATE\s+\w+)\b\s*\S",
    )
    .expect("valid pattern")
});

#[derive(Debug, PartialEq, Eq)]
pub struct Chunk {
    pub title: String,
    /// First line in the original file, from 1.
    pub line: i64,
    pub body: String,
}

/// Splits `redacted` near every 40 lines, at the start of a block when there is one close.
/// `original` gives the true line numbers when redaction removed lines.
pub fn chunks(path: &str, original: &str, redacted: &str) -> Vec<Chunk> {
    let lines: Vec<&str> = redacted.lines().collect();
    let numbers = line_numbers(original, &lines);
    let markdown = is_markdown(path);
    let headings = if markdown { headings(&lines) } else { Vec::new() };
    let name = path.rsplit('/').next().unwrap_or(path);
    let mut heading = None;
    let mut found = Vec::new();
    let mut start = 0;
    while start < lines.len() {
        if lines[start].trim().is_empty() {
            start += 1;
            continue;
        }
        let end = chunk_end(&lines, start, &headings);
        let block = &lines[start..end];
        let title = if markdown {
            let inherited = heading;
            let mut inside = (start..end).filter(|at| headings[*at]).map(|at| lines[at]);
            let first = inside.next();
            heading = inside.next_back().or(first).or(heading);
            let opens = headings[start];
            (if opens { first } else { inherited.or(first) }).map(|line| line.trim_start_matches('#'))
        } else {
            block.iter().copied().find(|line| DEFINITION.is_match(clip(line, MAX_LINE_BYTES)))
        };
        let title = title.map(|line| line.trim().trim_end_matches(['{', ':', '(']).trim_end());
        let body: Vec<&str> = block.iter().map(|line| clip(line, MAX_LINE_BYTES)).collect();
        found.push(Chunk {
            title: shorten(title.filter(|title| !title.is_empty()).unwrap_or(name), TITLE_CHARS),
            line: numbers.get(start).map_or(start, |number| *number) as i64 + 1,
            body: body.join("\n").trim_end().to_owned(),
        });
        start = end;
    }
    found
}

/// Which lines are headings. A `# comment` in a block of code is not one.
fn headings(lines: &[&str]) -> Vec<bool> {
    let mut fence: Option<&str> = None;
    lines
        .iter()
        .map(|line| {
            let text = line.trim_start();
            let mark = ["```", "~~~"].into_iter().find(|mark| text.starts_with(mark));
            match (fence, mark) {
                (None, Some(_)) => fence = mark,
                (Some(open), Some(close)) if open == close => fence = None,
                _ => return fence.is_none() && is_heading(line),
            }
            false
        })
        .collect()
}

fn chunk_end(lines: &[&str], start: usize, headings: &[bool]) -> usize {
    let mut bytes = 0;
    let mut limit = start;
    while limit < lines.len() && limit - start < MAX_LINES {
        bytes += lines[limit].len().min(MAX_LINE_BYTES) + 1;
        if bytes > MAX_CHUNK_BYTES && limit > start {
            break;
        }
        limit += 1;
    }
    if limit == lines.len() && limit - start <= MAX_LINES {
        return limit;
    }
    let score = |at: usize| {
        let after_blank = lines[at - 1].trim().is_empty();
        let line = lines[at];
        let outer = !line.is_empty() && !line.starts_with([' ', '\t', '}', ')', ']']);
        match (after_blank, outer) {
            _ if headings.get(at) == Some(&true) => 0,
            (true, true) => 0,
            (true, false) => 12,
            (false, true) => 16,
            (false, false) => 40,
        }
    };
    (start + MIN_LINES..limit)
        .min_by_key(|at| score(*at) + (at - start).abs_diff(TARGET_LINES))
        .unwrap_or(limit)
}

/// Original line index of every redacted line.
fn line_numbers(original: &str, redacted: &[&str]) -> Vec<usize> {
    let original: Vec<&str> = original.lines().collect();
    if original.len() == redacted.len() {
        return (0..redacted.len()).collect();
    }
    let mut at = 0;
    let mut numbers = Vec::with_capacity(redacted.len());
    for (index, line) in redacted.iter().enumerate() {
        numbers.push(at.min(original.len().saturating_sub(1)));
        let same = original.get(at) == Some(line);
        at += 1;
        if !same && let Some(next) = redacted[index + 1..].iter().find(|line| !line.trim().is_empty())
        {
            let gap = redacted[index + 1..]
                .iter()
                .take_while(|line| line.trim().is_empty())
                .count();
            if let Some(skipped) = original.iter().skip(at + gap).position(|line| line == next) {
                at += skipped;
            }
        }
    }
    numbers
}

/// `text` followed by the words inside its camelCase names, so 'payment date' finds paymentDate.
/// The tokenizer already splits on '_', '-' and other punctuation.
pub fn search_terms(text: &str) -> String {
    let mut terms = String::with_capacity(text.len() + text.len() / 4);
    terms.push_str(text);
    let mut seen = HashSet::new();
    for word in text.split(|letter: char| !letter.is_alphanumeric()) {
        if word.len() > 80 || !has_inner_capital(word) || !seen.insert(word) {
            continue;
        }
        let letters: Vec<char> = word.chars().collect();
        terms.push(' ');
        for (index, letter) in letters.iter().enumerate() {
            let boundary = index > 0
                && letter.is_uppercase()
                && (!letters[index - 1].is_uppercase()
                    || letters.get(index + 1).is_some_and(|next| next.is_lowercase()));
            if boundary {
                terms.push(' ');
            }
            terms.push(*letter);
        }
    }
    terms
}

fn has_inner_capital(word: &str) -> bool {
    word.chars().skip(1).any(char::is_uppercase) && word.chars().any(char::is_lowercase)
}

/// First heading, doc comment or meaningful line.
pub fn summary(path: &str, text: &str) -> String {
    let lines = || text.lines().take(200).map(|line| clip(line.trim(), MAX_LINE_BYTES));
    if is_markdown(path)
        && let lines = lines().collect::<Vec<_>>()
        && let Some(at) = headings(&lines).iter().position(|heading| *heading)
    {
        let heading = lines[at];
        return shorten(heading.trim_start_matches('#').trim(), SUMMARY_CHARS);
    }
    if let Some(title) = lines().find_map(|line| {
        let start = line.find("<title>")? + "<title>".len();
        line[start..].split("</title>").next().filter(|title| !title.is_empty())
    }) {
        return shorten(title.trim(), SUMMARY_CHARS);
    }
    let hash_comments = !matches!(
        path.rsplit('.').next(),
        Some("rs" | "c" | "h" | "cc" | "cpp" | "hpp" | "cs" | "css" | "scss" | "php" | "swift")
    );
    let mut fallback = None;
    for line in lines() {
        let comment = ["//!", "///", "//", "/**", "/*", "*", "\"\"\"", "'''", "<!--", "--", ";;"]
            .iter()
            .find_map(|mark| line.strip_prefix(mark))
            .or_else(|| line.strip_prefix('#').filter(|_| hash_comments && !line.starts_with("#!")));
        let words = comment
            .unwrap_or(line)
            .trim_matches(|letter: char| letter.is_whitespace() || "*/#-=\"'<>!".contains(letter));
        if words.chars().filter(|letter| letter.is_alphabetic()).count() < 3 || is_noise(words, line) {
            continue;
        }
        if comment.is_some() {
            return shorten(words, SUMMARY_CHARS);
        }
        // A comment below the first code describes that code, not the file.
        if !is_import(line) {
            fallback = Some(line.trim_end_matches(['{', '(']).trim_end());
            break;
        }
    }
    shorten(fallback.unwrap_or_default(), SUMMARY_CHARS)
}

fn is_noise(words: &str, line: &str) -> bool {
    let lower = words.to_lowercase();
    line.starts_with("#!")
        || line.starts_with("#[")
        || line.starts_with("#include")
        || lower.starts_with("<?")
        || lower.starts_with("doctype")
        || [
            "copyright", "spdx-", "licensed under", "use strict", "use client", "use server",
            "eslint", "@ts-", "prettier-", "coding:", "-*-", "@generated",
        ]
        .iter()
        .any(|mark| lower.contains(mark))
}

fn is_import(line: &str) -> bool {
    ["import ", "from ", "use ", "package ", "require", "using ", "extern ", "mod "]
        .iter()
        .any(|start| line.starts_with(start))
}

pub fn is_markdown(path: &str) -> bool {
    matches!(path.rsplit('.').next(), Some("md" | "mdx" | "markdown"))
}

fn is_heading(line: &str) -> bool {
    let text = line.trim_start_matches('#');
    let level = line.len() - text.len();
    (1..=6).contains(&level) && text.starts_with(' ') && !text.trim().is_empty()
}

fn clip(text: &str, max: usize) -> &str {
    &text[..text.floor_char_boundary(max)]
}

fn shorten(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}...", text[..end].trim_end()),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_cover_every_line_with_true_numbers() {
        let text: String = (0..400)
            .map(|n| match n % 20 {
                0 => format!("fn part{n}() {{\n"),
                18 => "}\n".to_owned(),
                19 => "\n".to_owned(),
                _ => format!("    step({n});\n"),
            })
            .collect();
        let lines: Vec<&str> = text.lines().collect();
        let chunks = chunks("a.rs", &text, &text);
        assert!(chunks.len() >= 8);
        for chunk in &chunks {
            let start = chunk.line as usize - 1;
            for (offset, line) in chunk.body.lines().enumerate() {
                assert_eq!(lines[start + offset], line);
            }
            assert!(chunk.body.starts_with("fn part"), "{}", chunk.body);
            assert!(chunk.title.starts_with("fn part"));
        }
        let kept: usize = chunks.iter().flat_map(|chunk| chunk.body.lines()).filter(|l| !l.is_empty()).count();
        assert_eq!(kept, lines.iter().filter(|line| !line.is_empty()).count());
    }

    #[test]
    fn line_numbers_survive_removed_lines() {
        let original = "a\nKEY1\nKEY2\nKEY3\n\nb\nc";
        let redacted = ["a", "[redacted]", "", "b", "c"];
        assert_eq!(line_numbers(original, &redacted), [0, 1, 4, 5, 6]);
    }

    #[test]
    fn long_lines_are_bounded() {
        let text = "é".repeat(400_000);
        let chunks = chunks("data.json", &text, &text);
        assert!(chunks.iter().all(|chunk| chunk.body.len() <= MAX_CHUNK_BYTES));
    }

    #[test]
    fn camel_case_is_split() {
        assert_eq!(search_terms("paymentDate"), "paymentDate payment Date");
        assert_eq!(search_terms("HTTPServer x"), "HTTPServer x HTTP Server");
        assert_eq!(search_terms("plain_name TODO"), "plain_name TODO");
    }

    #[test]
    fn summaries() {
        assert_eq!(summary("a.md", "---\nx: 1\n---\n# Billing rules\ntext"), "Billing rules");
        assert_eq!(summary("a.rs", "// Copyright someone\n\n//! Sends invoices.\nuse x;"), "Sends invoices.");
        assert_eq!(summary("a.py", "#!/usr/bin/env python\n\"\"\"Import rows.\"\"\"\n"), "Import rows.");
        assert_eq!(summary("a.ts", "import x from 'y'\n\nexport const rate = 2"), "export const rate = 2");
        assert_eq!(summary("a.html", "<!doctype html>\n<title>Checkout</title>"), "Checkout");
        assert_eq!(summary("a.txt", ""), "");
        assert_eq!(summary("a.md", "```sh\n# install it\n```\n# Setup"), "Setup");
    }

    #[test]
    fn code_comments_are_not_headings() {
        let text = format!("# Setup\n\n```sh\n# install it\n```\n{}", "words here\n".repeat(80));
        let titles: Vec<String> = chunks("a.md", &text, &text).into_iter().map(|chunk| chunk.title).collect();
        assert!(titles.len() > 1 && titles.iter().all(|title| title == "Setup"), "{titles:?}");
    }
}
