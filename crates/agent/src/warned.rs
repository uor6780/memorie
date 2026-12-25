//! Warnings that a chat already met. It corrected its own files, and the next one writes the same thing again
//! and pays the calls to find out.

use anyhow::Result;
use digest::shorten;
use rusqlite::params;
use store::Store;

/// Commands of the chat that are read, the last ones.
const COMMANDS: i64 = 60;
/// The end of an output; a long one starts with other things.
const END: i64 = 20_000;
const KINDS: usize = 3;
const EXAMPLE_CHARS: usize = 160;

struct Kind {
    /// The same words with other names and numbers.
    shape: String,
    example: String,
    places: Vec<String>,
}

/// What the commands of `session` warned about in `files`, those it changed: one line, with an example of each kind.
pub(crate) fn line(store: &Store, session: &str, files: &[String]) -> Result<Option<String>> {
    let mut query = store.conn.prepare_cached(
        "SELECT substr(body, -?3) FROM events WHERE session = ?1 AND tool = 'Bash' AND instr(lower(substr(body, -?3)), 'warning') > 0
         ORDER BY id DESC LIMIT ?2",
    )?;
    let outputs = query.query_map(params![session, COMMANDS, END], |row| row.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut kinds: Vec<Kind> = Vec::new();
    for output in &outputs {
        read(output, files, &mut kinds);
    }
    kinds.sort_by_key(|kind| std::cmp::Reverse(kind.places.len()));
    let told: Vec<_> = kinds
        .iter()
        .take(KINDS)
        .map(|kind| {
            let others = kind.places.len() - 1;
            let others = if others > 0 { format!(" and {others} more like it") } else { String::new() };
            format!("\"{}\"{others}", shorten(&digest::visible(&kind.example), EXAMPLE_CHARS))
        })
        .collect();
    Ok((!told.is_empty()).then(|| format!("- Commands of that chat warned about files it was writing: {}", told.join("; "))))
}

fn read(output: &str, files: &[String], kinds: &mut Vec<Kind>) {
    let lines: Vec<&str> = output.lines().map(str::trim).collect();
    let mut heading = None;
    for (at, line) in lines.iter().enumerate() {
        let own = place(line, files);
        // Some tools name the file once and list below it what they found.
        if own.is_some_and(|(_, word)| word == *line) {
            heading = own;
        } else if line.is_empty() {
            heading = None;
        }
        if !is_warning(line) {
            continue;
        }
        // Compilers point at the file in the line after.
        let after = || lines.get(at + 1).filter(|next| next.starts_with("-->")).and_then(|next| place(next, files));
        let Some((file, word)) = own.or_else(after).or(heading) else { continue };
        let example = line.strip_prefix("warning:").or(line.strip_prefix("Warning:")).unwrap_or(line).trim();
        let shape = shape(&example.replace(word, file).replace(file, ""));
        let place = format!("{word} {example}");
        match kinds.iter_mut().find(|kind| kind.shape == shape) {
            Some(kind) if kind.places.contains(&place) => {}
            Some(kind) => kind.places.push(place),
            None => kinds.push(Kind { shape, example: example.to_owned(), places: vec![place] }),
        }
    }
}

/// A line that gives a warning, and not code or a total that speaks of them.
fn is_warning(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    ["warning:", "warning[", "warning "].iter().any(|start| low.starts_with(start))
        || low.contains(": warning")
        || low.starts_with(|c: char| c.is_ascii_digit()) && low.split_whitespace().nth(1) == Some("warning")
}

/// The file of the chat that a line names, and the word that names it, with its line number.
fn place<'a>(line: &'a str, files: &'a [String]) -> Option<(&'a str, &'a str)> {
    line.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '"' | '\'' | '`' | ',')).find_map(|word| {
        let path = word.split(':').next().unwrap_or(word);
        let is_it = |file: &&String| path == file.as_str() || path.strip_suffix(file.as_str()).is_some_and(|rest| rest.ends_with('/'));
        files.iter().filter(|_| !path.is_empty()).find(is_it).map(|file| (file.as_str(), word))
    })
}

fn shape(text: &str) -> String {
    let mut shape = String::new();
    let mut is_name = false;
    for letter in text.chars() {
        if letter == '`' || letter == '\'' {
            is_name = !is_name;
        } else if !is_name && !letter.is_ascii_digit() {
            shape.push(letter);
        }
    }
    shape
}

#[cfg(test)]
mod tests {
    use super::*;
    use store::NewEvent;

    fn told(outputs: &[&str], files: &[&str]) -> Option<String> {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_at(&dir.path().join("memory.db"), dir.path()).unwrap();
        for body in outputs {
            let event = NewEvent { session: "a".into(), kind: "tool".into(), tool: Some("Bash".into()), body: (*body).into(), ..NewEvent::default() };
            store.add_event(&event).unwrap();
        }
        assert_eq!(line(&store, "another", &["src/a.py".to_owned()]).unwrap(), None);
        line(&store, "a", &files.iter().map(|file| (*file).to_owned()).collect::<Vec<_>>()).unwrap()
    }

    #[test]
    fn one_kind_is_told_once_with_how_often() {
        let first = "$ make\n  warning: src/a.py:14 is 130 wide\n  warning: src/b.py:3 is 121 wide\n  warning: src/old.py:9 is 140 wide\ndone, 3 warnings";
        let again = "$ make\n  warning: src/b.py:3 is 121 wide";
        assert_eq!(
            told(&[first, again], &["src/a.py", "src/b.py"]).unwrap(),
            "- Commands of that chat warned about files it was writing: \"src/b.py:3 is 121 wide\" and 1 more like it"
        );
    }

    #[test]
    fn the_file_can_stand_in_another_line() {
        let compiler = "$ build\nwarning: unused variable: `x`\n --> src/a.rs:3:5\n\nwarning: unused variable: `y`\n --> src/a.rs:9:5";
        let list = "$ lint\n/work/web/page.js\n  3:5  warning  Unexpected console statement  no-console\n\n2 problems";
        let said = told(&[list, compiler], &["src/a.rs", "web/page.js"]).unwrap();
        assert!(said.contains("\"unused variable: `x`\" and 1 more like it"), "{said}");
        assert!(said.contains("Unexpected console statement"), "{said}");
    }

    #[test]
    fn code_totals_and_files_of_others_are_no_warnings() {
        let outputs = ["$ cat src/a.py\nlog.warning(\"no\")\nprint(f\"  warning: {path}\")", "$ make\nwarning: src/old.py:1 is 130 wide\n0 warnings"];
        assert_eq!(told(&outputs, &["src/a.py"]), None);
    }
}
