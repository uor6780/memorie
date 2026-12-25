//! Commands that this computer's shell or tools refused before. Each new chat makes the same mistake again, and
//! pays a call for it. Only what really failed in this project: no general advice.

use anyhow::Result;
use digest::shorten;
use regex::Regex;
use rusqlite::params;
use std::sync::LazyLock;
use store::Store;

/// The last commands are enough, and reading them takes a few milliseconds.
const COMMANDS: i64 = 300;
const EVENTS: i64 = 6_000;
/// A command can carry a whole file, and what it was told comes after that: both ends are read.
const START: i64 = 2_000;
const END: i64 = 6_000;
/// Lines of output looked at.
const OUTPUT: usize = 200;
const MOST: usize = 3;
/// How many commands later the same program may have worked.
const NEAR: usize = 8;

/// What a tool says when the command was written in a way it does not take, not when the work itself failed.
const REFUSALS: [&str; 13] = [
    "illegal option", "invalid option", "unrecognized option", "unknown option", "unknown primary or operator",
    "command not found", "no matches found", "invalid command code", "undefined label", "extra characters at the end",
    "bad flag in substitute", "unterminated substitute", "expects \\ followed by text",
];
/// All of them in one pass. Almost no command has one, and that settles it.
static ANY_REFUSAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(&REFUSALS.map(regex::escape).join("|")).unwrap());
const SHELLS: [&str; 5] = ["(eval)", "zsh", "bash", "sh", "/bin/sh"];

struct Ran {
    session: String,
    command: String,
    output: String,
    may_be_refused: bool,
}

struct Slip {
    program: String,
    /// The word that the shell found no file for.
    glob: Option<String>,
    /// The same mistake looks different with each file, so its kind is the program and how it was called.
    kind: String,
    wrote: String,
    said: String,
    worked: Option<String>,
    times: usize,
}

/// The mistakes seen most, the latest first among equals, each on one line.
pub(crate) fn lines(store: &Store) -> Result<Vec<String>> {
    let mut query = store.conn.prepare_cached(
        "SELECT session, iif(octet_length(body) > ?3 + ?4 AND length(body) > ?3 + ?4, substr(body, 1, ?3) || char(10) || substr(body, -?4), body) FROM events
         WHERE tool = 'Bash' AND id > (SELECT coalesce(max(id), 0) FROM events) - ?2 ORDER BY id DESC LIMIT ?1",
    )?;
    let ran: Vec<Ran> = query
        .query_map(params![COMMANDS, EVENTS, START, END], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))?
        .filter_map(|row| row.ok().and_then(|(session, body)| read(session, &body)))
        .collect();
    let mut refused: Vec<Option<Slip>> = ran.iter().map(slip).collect();
    let is_refused: Vec<bool> = refused.iter().map(Option::is_some).collect();
    let mut slips: Vec<Slip> = Vec::new();
    for (at, run) in ran.iter().enumerate() {
        let Some(slip) = refused[at].take() else { continue };
        // Read from the newest: what came later stands before it.
        let worked = || {
            ran[..at].iter().zip(&is_refused).rev().filter(|(later, _)| later.session == run.session).take(NEAR).find_map(|(later, is_refused)| {
                if *is_refused || later.output.starts_with("Exit code") {
                    return None;
                }
                split(&later.command).find(|part| slip.is_like(part)).map(str::to_owned)
            })
        };
        match slips.iter_mut().find(|known| known.kind == slip.kind) {
            Some(known) => {
                known.times += 1;
                if known.worked.is_none() {
                    known.worked = worked();
                }
            }
            None => slips.push(Slip { worked: worked(), ..slip }),
        }
    }
    // What happened once, and nothing says how to do it, may never come back.
    slips.retain(|slip| slip.times > 1 || slip.worked.is_some() || slip.kind.starts_with("not found"));
    slips.sort_by_key(|slip| std::cmp::Reverse(slip.times));
    Ok(slips.into_iter().take(MOST).map(|slip| slip.line()).collect())
}

impl Slip {
    /// Whether `part` is another way to write the same command, and not only the same program doing something else.
    fn is_like(&self, part: &str) -> bool {
        let words = |text: &str| -> Vec<String> {
            text.split_whitespace().skip(1).map(|word| word.replace(['\'', '"', '\\'], "")).filter(|word| !word.is_empty() && !word.contains('>')).collect()
        };
        if part == self.wrote {
            return false;
        }
        let (wrote, other) = (words(&self.wrote), words(part));
        let is_same = program_of(part) == Some(self.program.as_str());
        // A program that does not exist here has another name, and the rest is written the same.
        if self.kind.starts_with("not found") {
            return !is_same && !wrote.is_empty() && wrote.iter().zip(&other).take(2).filter(|(one, other)| one == other).count() == wrote.len().min(2);
        }
        if !is_same {
            return false;
        }
        if let Some(glob) = &self.glob {
            return other.contains(glob);
        }
        let (options, rest): (Vec<_>, Vec<_>) = wrote.iter().partition(|word| word.starts_with('-'));
        // When an option was refused, the right way is without it. In any other case it does the same with it.
        if options.is_empty() || self.said.contains("option") || self.said.contains("primary") {
            return rest.iter().any(|word| other.contains(word));
        }
        options.iter().all(|option| other.contains(option))
    }

    fn line(&self) -> String {
        let show = |text: &str, most| shorten(&digest::visible(text).split_whitespace().collect::<Vec<_>>().join(" "), most);
        let times = if self.times > 1 { format!(", {} times", self.times) } else { String::new() };
        let wrote = self.glob.as_ref().unwrap_or(&self.wrote);
        let Some(worked) = &self.worked else {
            return format!("- Refused here{times}: `{}` said \"{}\".", show(wrote, 80), show(&self.said, 120));
        };
        // Up to where the two differ is all there is to learn.
        let (before, after): (Vec<_>, Vec<_>) = (wrote.split_whitespace().collect(), worked.split_whitespace().collect());
        let same = before.iter().zip(&after).take_while(|(one, other)| one == other).count() + 1;
        let start = |words: &[&str]| if words.len() > same { format!("{} ...", show(&words[..same].join(" "), 80)) } else { show(&words.join(" "), 80) };
        let wrote = if self.glob.is_some() { show(wrote, 80) } else { start(&before) };
        let worked = if self.glob.is_some() { show(worked, 80) } else { start(&after) };
        format!("- On this computer `{wrote}` was refused{times}, and `{worked}` worked.")
    }
}

/// The body of the event: `$ command`, which can have several lines, and what it printed.
fn read(session: String, body: &str) -> Option<Ran> {
    // A name with a line break in it cuts the message in two.
    let body = body.strip_prefix("$ ")?.replace("\n\": ", "\": ");
    let may_be_refused = ANY_REFUSAL.is_match(&body);
    // A failure starts with its exit code. Without it, the first line that is a refusal ends the command.
    let end = body.find("\nExit code ").or_else(|| {
        if !may_be_refused {
            return None;
        }
        let mut from = 0;
        body.split_inclusive('\n').find_map(|line| {
            let start = from;
            from += line.len();
            (start > 0 && refusal(line).is_some()).then(|| start - 1)
        })
    });
    // Nothing marks where a command that worked ends, and any line of it may hold the right way to write it.
    let end = end.unwrap_or(body.len());
    Some(Ran { session, command: body[..end].to_owned(), output: body[end..].trim_start_matches('\n').to_owned(), may_be_refused })
}

/// The program that complains, when the line is a complaint.
fn refusal(line: &str) -> Option<&str> {
    let (program, said) = line.trim().split_once(':')?;
    (!program.is_empty() && !program.contains(char::is_whitespace) && REFUSALS.iter().any(|text| said.contains(text))).then_some(program)
}

fn slip(run: &Ran) -> Option<Slip> {
    if !run.may_be_refused {
        return None;
    }
    run.output.lines().take(OUTPUT).find_map(|line| {
        let program = refusal(line)?;
        let said = line.trim();
        if !SHELLS.contains(&program) {
            let name = program.rsplit('/').next().unwrap_or(program);
            let wrote = part_with(&run.command, name)?;
            let options: Vec<&str> = wrote.split_whitespace().skip(1).take_while(|word| word.starts_with('-')).collect();
            return Some(Slip {
                program: name.to_owned(),
                glob: None,
                kind: format!("{name} {}", options.join(" ")),
                wrote: wrote.to_owned(),
                said: said.to_owned(),
                worked: None,
                times: 1,
            });
        }
        // The shell names the word it did not take: `zsh: command not found: timeout`, `bash: line 1: timeout: command not found`.
        let word = match said.rsplit_once("not found: ").or_else(|| said.rsplit_once("no matches found: ")) {
            Some((_, word)) => word.trim(),
            None => said.strip_suffix(": command not found")?.rsplit(' ').next()?,
        };
        let is_glob = said.contains("no matches found");
        let wrote = split(&run.command).find(|part| part.split_whitespace().any(|found| found == word || is_glob && found.contains(word)))?;
        let program = wrote.split_whitespace().next()?.to_owned();
        let kind = if is_glob { "no matches found".to_owned() } else { format!("not found {word}") };
        let glob = is_glob.then(|| word.to_owned());
        Some(Slip { program, glob, kind, wrote: wrote.to_owned(), said: said.to_owned(), worked: None, times: 1 })
    })
}

/// The commands of a text, roughly: one that goes on in the next line is cut there.
fn split(command: &str) -> impl Iterator<Item = &str> {
    command.lines().flat_map(commands).map(bare).filter(|part| !part.is_empty())
}

/// Without the `NAME=value` that sets a command up, nor the bracket of a group.
fn bare(part: &str) -> &str {
    let mut part = part.trim().trim_start_matches(['(', '{', ' ']);
    while let Some((first, rest)) = part.split_once(' ')
        && first.split_once('=').is_some_and(|(name, _)| !name.is_empty() && name.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '_'))
        && !first.contains(['"', '\'', '$', '`'])
    {
        part = rest.trim_start();
    }
    part
}

/// The commands of one line. What is between quotes separates nothing.
fn commands(line: &str) -> Vec<&str> {
    // Most lines are one command, or text of a file.
    if !line.bytes().any(|letter| matches!(letter, b';' | b'|' | b'&')) {
        return vec![line];
    }
    let (mut quote, mut escaped, mut before) = (None, false, ' ');
    line.split(|letter: char| {
        // `2>&1` is one word.
        let is_target = std::mem::replace(&mut before, letter) == '>';
        if std::mem::take(&mut escaped) {
            return false;
        }
        match (quote, letter) {
            (Some(open), _) if open == letter => quote = None,
            (None, '\'' | '"') => quote = Some(letter),
            (None | Some('"'), '\\') => escaped = true,
            (None, ';' | '|' | '&') => return !is_target,
            _ => {}
        }
        false
    })
    .collect()
}

fn program_of(part: &str) -> Option<&str> {
    part.split_whitespace().next()?.rsplit('/').next()
}

fn part_with<'a>(command: &'a str, program: &str) -> Option<&'a str> {
    split(command).find(|part| program_of(part) == Some(program))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use store::NewEvent;

    fn said(runs: &[(&str, &str, &str)]) -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap().join("work");
        fs::create_dir(&root).unwrap();
        let store = Store::open_at(&dir.path().join("data/memory.db"), &root).unwrap();
        for (session, command, output) in runs {
            store
                .add_event(&NewEvent {
                    session: (*session).into(),
                    agent: "claude".into(),
                    kind: "tool".into(),
                    tool: Some("Bash".into()),
                    path: None,
                    title: (*command).into(),
                    body: format!("$ {command}\n{output}"),
                })
                .unwrap();
        }
        lines(&store).unwrap()
    }

    #[test]
    fn the_same_mistake_is_one_line_with_what_worked() {
        let lines = said(&[
            ("a", "cd src && sed -i 's/a/b/' x.js", "Exit code 1\nsed: 1: \"x.js\": invalid command code x"),
            ("a", "sed -i '' 's/a/b/' x.js", ""),
            ("b", "sed -i 's/c/d/' utils.js && npm test", "Exit code 1\nsed: 1: \"utils.js\": undefined label 'tils.js'"),
        ]);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("2 times"), "{lines:?}");
        assert!(lines[0].ends_with("and `sed -i '' ...` worked."), "{lines:?}");
    }

    #[test]
    fn the_shell_names_the_word_it_refused() {
        let lines = said(&[
            ("a", "timeout 5 npm test", "Exit code 127\n(eval):1: command not found: timeout"),
            ("a", "grep -r x --include=*.ts .", "Exit code 1\n(eval):1: no matches found: --include=*.ts"),
            ("a", "grep -r x src", "a.ts: x"),
            ("a", "grep -r x --include='*.ts' .", "a.ts: x"),
            ("b", "ls; gtime make", "bash: line 1: gtime: command not found"),
        ]);
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(lines.iter().any(|line| line.contains("`timeout 5 npm test`")), "{lines:?}");
        assert!(lines.iter().any(|line| line.contains("`--include=*.ts` was refused") && line.contains("--include='*.ts' .` worked")), "{lines:?}");
        assert!(lines.iter().any(|line| line.contains("`gtime make`")), "{lines:?}");
    }

    #[test]
    fn failures_of_the_work_and_texts_being_read_are_not_mistakes() {
        let lines = said(&[
            ("a", "npm test", "Exit code 1\nAssertionError: 3 !== 4"),
            ("a", "grep zz app", "Exit code 1"),
            ("a", "ls -Z", "Exit code 1\nls: invalid option -- Z"),
            ("a", "ls nothere", "Exit code 1\nls: nothere: No such file or directory"),
            ("a", "cat old.log", "sed: 1: \"x.js\": invalid command code x\n(eval):1: command not found: timeout"),
        ]);
        assert_eq!(lines, Vec::<String>::new());
    }

    #[test]
    fn a_long_command_hides_neither_the_mistake_nor_what_worked() {
        let file = "x = 1  # don't\n".repeat(900);
        let long = |end: &str| format!("python3 - <<'E'\n{file}E\n{end}");
        let lines = said(&[
            ("a", &long("sed -i '/a|b;c/d' notes.md; ls"), "sed: 1: \"notes.md\n\": invalid command code o\nnotes.md"),
            ("a", &long("sed -i '' '/a|b;c/d' notes.md && ls"), "notes.md"),
        ]);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(lines[0], "- On this computer `sed -i '/a|b;c/d' ...` was refused, and `sed -i '' ...` worked.");
    }

    #[test]
    fn a_pattern_without_files_shows_only_that_word() {
        let refused = "(eval):1: no matches found: tests/*bus*";
        let once = [("a", "grep -rn \"a|b\" config tests/*bus* 2>/dev/null | head", refused)];
        assert_eq!(said(&once), Vec::<String>::new());
        let lines = said(&[once[0], ("b", "cat tests/*bus*", refused)]);
        assert_eq!(lines, [format!("- Refused here, 2 times: `tests/*bus*` said \"{refused}\".")]);
    }

    #[test]
    fn another_use_of_the_same_program_is_not_the_cure() {
        let refused = ("a", "sed -i 's/a/b/' model.py", "sed: 1: \"model.py\": invalid command code m");
        assert_eq!(said(&[refused, ("a", "sed -n 1,25p model.py", "x")]), Vec::<String>::new());
        let lines = said(&[refused, ("a", "sed -n 1,25p model.py", "x"), ("a", "sed -i '' 's/c/d/' other.py", "")]);
        assert!(lines.len() == 1 && lines[0].ends_with("and `sed -i '' ...` worked."), "{lines:?}");
        let lines = said(&[
            ("a", "grep -P 'x+' app.log", "grep: invalid option -- P"),
            ("a", "grep -c y other.log", "0"),
            ("a", "grep -E 'x+' app.log", "xx"),
        ]);
        assert_eq!(lines, ["- On this computer `grep -P ...` was refused, and `grep -E ...` worked."]);
        let lines = said(&[
            ("a", "cd app && python run_tests.py 2>&1 | tail -3", "(eval):1: command not found: python"),
            ("a", "ls; python3 -V; python3 run_tests.py", "ok"),
        ]);
        assert_eq!(lines, ["- On this computer `python ...` was refused, and `python3 ...` worked."]);
        let lines = said(&[
            ("a", "ls; (X=src python -m unittest discover -s tests 2>&1 | tail -5)", "(eval):1: command not found: python"),
            ("a", "python3 -m http.server --help", "usage"),
        ]);
        assert!(lines.len() == 1 && lines[0].contains("`python -m unittest discover -s tests 2>&1` said"), "{lines:?}");
        let lines = said(&[
            ("a", "X=src python -m unittest discover 2>&1 | tail -5", "(eval):1: command not found: python"),
            ("a", "X=src python3 -m unittest discover 2>&1", "OK"),
        ]);
        assert_eq!(lines, ["- On this computer `python ...` was refused, and `python3 ...` worked."]);
    }
}
