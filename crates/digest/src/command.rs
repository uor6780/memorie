//! Reads shell commands well enough to know what they check and whether their exit code is reliable.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Operator {
    And,
    Or,
    Pipe,
    Sequence,
    Background,
    End,
}

pub(crate) struct Segment {
    pub words: Vec<String>,
    pub then: Operator,
    /// Subshells, `( ... )`, that open before it and close after it.
    pub enters: usize,
    pub leaves: usize,
}

/// What is known about a command line before looking at its output.
pub(crate) struct Command {
    /// The command without output filters, so that `x | tail -5` and `x` are the same check.
    pub canonical: String,
    pub check: bool,
    /// Runs the project's own program, so a crash in it is worth remembering.
    pub program: bool,
    /// The exit code belongs to the check and to nothing else.
    pub exact_exit: bool,
    /// The whole line only succeeds when the check does.
    pub success_is_exact: bool,
    /// Part of the output may be missing, so "no failure seen" proves nothing.
    pub filtered: bool,
    /// Checks that print nothing when they pass.
    pub silent_on_success: bool,
    pub several_checks: bool,
    /// Every check is `cargo build` or the like, which is done when it says "Finished".
    pub compile_only: bool,
    /// Long output from it is progress and results, never content somebody asked to read.
    pub noisy: bool,
}

/// How freely the output of a command line may be rewritten.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// It may show the text of a file that will be edited: never rewritten.
    Exact,
    /// Lines found by a search tool.
    Search,
    /// Names, sizes, states.
    Listing,
    /// Whatever a program prints: only colours and repetitions are removed.
    Unknown,
}

/// The texts a command mentions, in lower case, to recognise what it was looking for.
pub(crate) fn literals(cmd: &str) -> Vec<String> {
    let mut found: Vec<String> = cmd
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|word| word.len() >= 3)
        .map(str::to_ascii_lowercase)
        .collect();
    found.sort();
    found.dedup();
    found
}

pub(crate) fn is_check(cmd: &str) -> bool {
    segments(cmd).iter().any(|segment| check_words(&segment.words))
}

impl Command {
    pub fn kind(cmd: &str) -> Kind {
        let parts = segments(cmd);
        let mut kind = None;
        for (at, part) in parts.iter().enumerate() {
            let mut words = &part.words[..];
            while let [first, rest @ ..] = words
                && matches!(first.as_str(), "do" | "then" | "else" | "if" | "while" | "until" | "!" | "{")
            {
                words = rest;
            }
            let words = tool_words(words);
            let Some(name) = words.first().map(String::as_str) else { continue };
            let piped = at > 0 && parts[at - 1].then == Operator::Pipe;
            let verb = action(&words[1..], &["-C", "-c"]).0;
            let this = match name {
                "cat" | "sed" | "head" | "tail" | "awk" | "sort" | "uniq" | "cut" | "tee" | "tr" | "wc" | "xargs"
                    if piped && name != "xargs" => continue,
                "grep" | "egrep" | "fgrep" | "rg" | "ag" => {
                    if piped && kind.is_some() {
                        continue;
                    }
                    Kind::Search
                }
                "git" if verb == "grep" => Kind::Search,
                "git" if words.iter().any(|word| matches!(word.as_str(), "-p" | "-u" | "--patch")) => Kind::Exact,
                "git" if matches!(verb, "status" | "log" | "branch" | "ls-files" | "push" | "pull" | "fetch" | "add"
                    | "commit" | "checkout" | "stash" | "remote" | "worktree" | "merge" | "rebase" | "tag") => Kind::Listing,
                "ls" | "find" | "fd" | "tree" | "du" | "ps" | "wc" | "stat" | "df" | "lsof" => Kind::Listing,
                "echo" | "printf" | "true" | ":" | "exit" | "sleep" | "date" | "mkdir" | "rm" | "cp" | "mv" | "touch"
                | "kill" | "pkill" | "pgrep" | "test" | "[" | "[[" | "for" | "done" | "fi" | "which" | "pwd" | "chmod" => continue,
                _ if is_setup(&part.words) => continue,
                _ if check_words(&words) || install_words(&words) => Kind::Listing,
                "cat" | "sed" | "head" | "tail" | "awk" | "nl" | "bat" | "less" | "more" | "tac" | "cut" | "perl" | "sort" | "uniq" | "memorie" | "diff" | "git" | "xargs" | "gh" => Kind::Exact,
                _ => Kind::Unknown,
            };
            kind = Some(match (kind, this) {
                (None, this) => this,
                (Some(Kind::Exact), _) | (_, Kind::Exact) => Kind::Exact,
                (Some(Kind::Unknown), _) | (_, Kind::Unknown) => Kind::Unknown,
                (Some(Kind::Search), _) | (_, Kind::Search) => Kind::Search,
                _ => Kind::Listing,
            });
        }
        // The body of a here-document and what follows it were not read.
        match kind {
            Some(kind) if !cmd.contains("<<") => kind,
            Some(Kind::Exact) => Kind::Exact,
            _ if cmd.contains("cat ") || cmd.contains("sed ") => Kind::Exact,
            _ => Kind::Unknown,
        }
    }

    pub fn parse(cmd: &str) -> Self {
        let parts = segments(cmd);
        let pipefail = cmd.contains("pipefail");
        let is_unread = parts.iter().any(|part| part.words.iter().any(|word| word == UNREAD));
        let first = parts.iter().position(is_main);
        let last = parts.iter().rposition(is_main);
        let checks = parts.iter().filter(|s| check_words(&s.words)).count();

        let mut canonical = String::new();
        let mut exact_exit = first.is_some() && first == last;
        // In `a || check`, the line also succeeds when the check never ran.
        let may_skip = first.is_some_and(|at| at > 0 && parts[at - 1].then == Operator::Or);
        let mut success_is_exact = first.is_some() && !may_skip && !is_unread;
        let mut filtered = false;
        // Whether what a filter reads comes from a check.
        let mut is_main_pipe = false;
        let mut depth = 0;
        // For each subshell, whether its start is in `canonical`.
        let mut shells: Vec<bool> = Vec::new();
        for (at, part) in parts.iter().enumerate() {
            let name = part.words.first().map_or("", String::as_str);
            let is_piped = at > 0 && parts[at - 1].then == Operator::Pipe;
            is_main_pipe = is_main(part) || is_main_pipe && is_piped;
            // Writing files before a check is no part of it.
            let is_text = !is_main(part) && part.enters + part.leaves == 0 && part.words.iter().any(|word| word == "<<");
            if is_filter(name) && is_piped {
                filtered |= is_main_pipe && !matches!(name, "tail" | "tee" | "cat");
            } else if is_text && first.is_some() {
            } else if !(matches!(name, "echo" | "true" | ":" | "exit") && last.is_some_and(|l| at > l)) {
                if !canonical.is_empty() {
                    canonical.push_str(" && ");
                }
                canonical.push_str(&"(".repeat(part.enters));
                shells.extend(std::iter::repeat_n(true, part.enters));
                canonical.push_str(&visible_words(&part.words).join(" "));
            }
            shells.resize(shells.len().max(depth + part.enters), false);
            depth += part.enters;
            for _ in 0..part.leaves.min(depth) {
                depth -= 1;
                if shells.pop() == Some(true) {
                    canonical.push(')');
                }
            }
            filtered |= is_main_pipe && part
                .words
                .iter()
                .any(|word| word.contains('>') && !word.contains(">&") && word != "2>/dev/stdout");
            if last.is_none_or(|l| at < l) {
                exact_exit &= is_main(part) || is_setup(&part.words);
            }
            if first.is_some_and(|f| at >= f) {
                let reliable = matches!(part.then, Operator::And | Operator::End)
                    || (part.then == Operator::Pipe && pipefail);
                success_is_exact &= reliable;
                exact_exit &= part.then == Operator::End || (part.then == Operator::Pipe && pipefail);
            }
        }
        // Kept in a variable first, and then only some of its lines shown.
        filtered |= crate::proof::hides(&parts);
        let silent_on_success = checks == 1
            && parts.iter().any(|s| {
                let words = tool_words(&s.words);
                matches!(words.first().map(String::as_str), Some("tsc" | "vue-tsc" | "eslint"))
                    || (words.first().is_some_and(|w| w == "go")
                        && words.get(1).is_some_and(|w| w == "build" || w == "vet"))
            });
        let noisy = first.is_some() || parts.iter().any(|s| install_words(&s.words));
        let only_noise = parts.iter().enumerate().all(|(at, s)| {
            let name = s.words.first().map_or("", String::as_str);
            check_words(&s.words)
                || install_words(&s.words)
                || is_setup(&s.words)
                || matches!(name, "echo" | "true" | ":" | "exit")
                || (at > 0 && matches!(name, "tail" | "head" | "tee"))
        });
        Self {
            canonical,
            check: checks > 0,
            program: first.is_some() && checks == 0,
            exact_exit,
            success_is_exact,
            filtered,
            silent_on_success,
            several_checks: if checks > 0 { checks } else { parts.iter().filter(|part| is_main(part)).count() } > 1,
            compile_only: parts.iter().filter(|s| check_words(&s.words)).all(|s| {
                let words = tool_words(&s.words);
                let (verb, _) = action(&words[1..], &["--manifest-path", "-C"]);
                words[0] == "cargo" && matches!(verb, "build" | "b" | "check" | "c" | "clippy")
            }),
            noisy: noisy && only_noise,
        }
    }
}

/// A check, or the project's own program.
pub(crate) fn is_main(part: &Segment) -> bool {
    check_words(&part.words) || program_words(&part.words)
}

pub(crate) fn visible_words(words: &[String]) -> Vec<String> {
    words
        .iter()
        .filter(|word| !matches!(word.as_str(), "2>&1" | "1>&2" | "&>1"))
        .map(|word| {
            let special = word.is_empty() || word.contains([' ', '\t', '\n', ';', '&', '|', '(', ')', '#', '"', '\'', '*', '<']);
            if special && !word.contains(">&") {
                format!("'{}'", word.replace('\'', "'\\''"))
            } else {
                word.clone()
            }
        })
        .collect()
}

fn is_filter(name: &str) -> bool {
    matches!(
        name,
        "tail" | "head" | "tee" | "grep" | "egrep" | "rg" | "sed" | "awk" | "cat" | "less" | "sort" | "uniq" | "wc" | "cut"
    )
}

fn is_setup(words: &[String]) -> bool {
    match words.first().map(String::as_str) {
        None => true,
        Some("cd" | "export" | "source" | "." | "set" | "unset" | "pushd" | "ulimit") => true,
        _ => words.iter().all(|word| is_variable(word)),
    }
}

pub(crate) fn is_variable(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty()
            && !name.starts_with(|c: char| c.is_ascii_digit())
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    })
}

pub(crate) fn segments(cmd: &str) -> Vec<Segment> {
    let parts = split(cmd);
    if let [only] = parts.as_slice()
        && let [shell, flag, script] = only.words.as_slice()
        && matches!(base(shell), "bash" | "sh" | "zsh")
        && flag.starts_with('-')
        && flag.ends_with('c')
    {
        return split(script);
    }
    parts
}

/// Stands for a here-document whose end is not known. What comes after it was not read.
const UNREAD: &str = "<<?";

fn split(cmd: &str) -> Vec<Segment> {
    let mut parts = Vec::new();
    let mut words = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut enters = 0;
    // Here-documents of this line, whose bodies start on the next one: the word that ends each, and `<<-`.
    let mut bodies: Vec<(String, bool)> = Vec::new();
    // Open `$(` in the current command: their `)` closes no subshell.
    let mut inside = 0;
    let mut chars = cmd.chars().peekable();
    macro_rules! end_word {
        () => {
            if in_word {
                words.push(std::mem::take(&mut word));
                in_word = false;
            }
        };
    }
    macro_rules! end_segment {
        ($operator:expr) => {
            end_word!();
            // `( ... ) 2>&1` is still the subshell.
            if parts.last().is_some_and(|part: &Segment| part.leaves > 0) && words.iter().all(|word| word.contains('>')) {
                words.clear();
            }
            if !words.is_empty() {
                parts.push(Segment {
                    words: std::mem::take(&mut words),
                    then: $operator,
                    enters: std::mem::take(&mut enters),
                    leaves: 0,
                });
            } else if let Some(part) = parts.last_mut()
                && part.leaves > 0
                && part.then == Operator::End
            {
                part.then = $operator;
            }
        };
    }
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' => {
                in_word = true;
                while let Some(inner) = chars.next() {
                    if inner == c {
                        break;
                    }
                    if inner == '\\' && c == '"' {
                        word.extend(chars.next());
                    } else {
                        word.push(inner);
                    }
                }
            }
            '\\' => match chars.next() {
                Some('\n') | None => {}
                Some(next) => {
                    in_word = true;
                    word.push(next);
                }
            },
            '#' if !in_word => while chars.next_if(|&next| next != '\n').is_some() {},
            // The body of a here-document is input, not commands. A here-string, `<<<`, is only a word.
            '<' if chars.peek() == Some(&'<') => {
                chars.next();
                if chars.next_if_eq(&'<').is_some() {
                    if in_word {
                        words.push(std::mem::take(&mut word));
                    }
                    in_word = true;
                    word.push_str("<<<");
                    continue;
                }
                end_word!();
                let has_tabs = chars.next_if_eq(&'-').is_some();
                while chars.next_if(|next| matches!(next, ' ' | '\t')).is_some() {}
                let mut end = String::new();
                while let Some(letter) = chars.next_if(|next| !next.is_whitespace() && !matches!(next, ';' | '&' | '|' | '<' | '>' | '(' | ')')) {
                    if !matches!(letter, '\'' | '"' | '\\') {
                        end.push(letter);
                    }
                }
                if end.is_empty() || end.contains(['$', '`']) {
                    words.push(UNREAD.to_owned());
                    break;
                }
                words.push("<<".to_owned());
                bodies.push((end, has_tabs));
            }
            '&' if word.ends_with('>') || chars.peek() == Some(&'>') => {
                in_word = true;
                word.push(c);
            }
            '&' if chars.next_if_eq(&'&').is_some() => {
                end_segment!(Operator::And);
            }
            '&' => {
                end_segment!(Operator::Background);
            }
            '|' if chars.next_if_eq(&'|').is_some() => {
                end_segment!(Operator::Or);
            }
            '|' => {
                chars.next_if_eq(&'&');
                end_segment!(Operator::Pipe);
            }
            ';' | '\n' => {
                end_segment!(Operator::Sequence);
                for (end, has_tabs) in bodies.drain(..).take_while(|_| c == '\n') {
                    while chars.peek().is_some() {
                        let line: String = std::iter::from_fn(|| chars.next_if(|next| *next != '\n')).collect();
                        chars.next();
                        if end == if has_tabs { line.trim_start_matches('\t') } else { &line } {
                            break;
                        }
                    }
                }
            }
            '(' if !in_word => enters += 1,
            '(' => {
                inside += 1;
                word.push(c);
            }
            ')' if inside > 0 => {
                inside -= 1;
                in_word = true;
                word.push(c);
            }
            // The end of a subshell also ends the command in it, and what comes next says how they are joined.
            ')' => {
                end_segment!(Operator::End);
                if let Some(part) = parts.last_mut() {
                    part.leaves += 1;
                }
            }
            c if c.is_whitespace() => {
                end_word!();
            }
            c => {
                in_word = true;
                word.push(c);
            }
        }
    }
    if in_word {
        words.push(word);
    }
    if !words.is_empty() {
        parts.push(Segment { words, then: Operator::End, enters, leaves: 0 });
    } else if let Some(part) = parts.last_mut()
        && part.then == Operator::Sequence
    {
        part.then = Operator::End;
    }
    parts
}

fn base(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

/// Drops variables, wrappers and package runners: `CI=1 pnpm exec vitest run` becomes `vitest run`.
fn tool_words(words: &[String]) -> Vec<String> {
    let mut rest: Vec<String> = words.to_vec();
    loop {
        let Some(first) = rest.first() else { return rest };
        let name = base(first).to_owned();
        let second = rest.get(1).map_or("", String::as_str).to_owned();
        let drop = if is_variable(first) {
            // `out=$(cargo test 2>&1)`: what closes the variable is no part of the command in it.
            let first = first.clone();
            if first.contains("=$(") && !first.contains(')')
                && let Some(last) = rest.last_mut()
                && last.ends_with(')')
            {
                last.pop();
            }
            // `out=$(cargo test)`: a check is one also when its output is kept for later.
            if let Some((_, inner)) = first.split_once("=$(") && !first.contains(')') && !inner.is_empty() {
                let kept: Vec<String> = std::iter::once(inner.to_owned()).chain(rest[1..].iter().cloned()).collect();
                if check_words(&kept) {
                    rest = kept;
                    continue;
                }
            }
            1
        } else {
            match name.as_str() {
                "sudo" | "time" | "env" | "command" | "nice" | "nohup" | "npx" | "bunx" | "pnpx" | "xvfb-run"
                | "exec" => 1 + rest[1..].iter().take_while(|word| word.starts_with('-')).count(),
                "timeout" | "gtimeout" => 2,
                "pnpm" | "npm" | "yarn" | "bun" if matches!(second.as_str(), "exec" | "dlx" | "x") => 2,
                "uv" | "poetry" | "pipenv" | "pdm" | "hatch" | "rye" if second == "run" => 2,
                "bundle" if second == "exec" => 2,
                "python" | "python3" | "py" => {
                    let flags = rest[1..].iter().take_while(|word| word.starts_with('-') && *word != "-m").count();
                    if rest.get(flags + 1).is_some_and(|word| word == "-m") && !inline_code(&name, &rest[1..=flags]) {
                        flags + 2
                    } else {
                        0
                    }
                }
                _ => 0,
            }
        };
        if drop == 0 {
            rest[0] = name;
            return rest;
        }
        rest.drain(..drop.min(rest.len()));
        while rest.first().is_some_and(|word| word == "--") {
            rest.remove(0);
        }
    }
}

/// The first word that is not an option, skipping the values of the options in `with_value`.
fn action<'a>(args: &'a [String], with_value: &[&str]) -> (&'a str, &'a [String]) {
    let mut at = 0;
    while let Some(word) = args.get(at) {
        if with_value.contains(&word.as_str()) {
            at += 2;
        } else if word.starts_with(['-', '+']) {
            at += 1;
        } else {
            return (word, &args[at + 1..]);
        }
    }
    ("", &[])
}

fn check_script(name: &str) -> bool {
    let head = name.split([':', '-', '_', '.']).next().unwrap_or(name);
    matches!(
        head,
        "test" | "tests" | "lint" | "typecheck" | "check" | "build" | "tsc" | "types" | "e2e" | "unit" | "ci" | "verify"
            | "validate" | "spec" | "coverage" | "vitest" | "jest" | "eslint" | "clippy"
    ) || name.starts_with("type-check")
}

const PACKAGE_OPTIONS: &[&str] = &["--filter", "-F", "-C", "--prefix", "--cwd", "--dir", "-w", "--workspace"];

pub(crate) fn check_words(words: &[String]) -> bool {
    let words = tool_words(words);
    let Some((name, args)) = words.split_first() else { return false };
    let has = |flag: &str| args.iter().any(|arg| arg == flag);
    if has("--help") || has("--version") || has("-h") || has("--init") {
        return false;
    }
    let (verb, rest) = action(args, &["--manifest-path", "-C", "--project", "-p", "-f"]);
    match name.as_str() {
        "cargo" => {
            matches!(verb, "test" | "t" | "check" | "c" | "build" | "b" | "clippy" | "nextest" | "deny" | "audit")
                || (verb == "fmt" && has("--check"))
                || (verb == "miri" && rest.first().is_some_and(|word| word == "test"))
        }
        "npm" | "pnpm" | "yarn" | "bun" => {
            let (verb, rest) = action(args, PACKAGE_OPTIONS);
            match verb {
                "run" | "run-script" => check_script(action(rest, PACKAGE_OPTIONS).0),
                "t" => name == "npm" || name == "pnpm",
                "install" | "add" | "i" | "remove" => false,
                _ if check_script(verb) => true,
                _ if name == "yarn" || name == "pnpm" => {
                    let from = args.iter().position(|arg| arg == verb).unwrap_or(args.len());
                    !verb.is_empty() && !matches!(verb, "yarn" | "pnpm") && check_words(&args[from..])
                }
                _ => false,
            }
        }
        "vitest" | "jest" | "mocha" | "ava" | "tap" | "tsc" | "vue-tsc" | "eslint" | "oxlint" | "stylelint"
        | "svelte-check" | "pytest" | "py.test" | "tox" | "nox" | "mypy" | "pyright" | "basedpyright" | "flake8"
        | "pylint" | "unittest" | "golangci-lint" | "staticcheck" | "ctest" | "ninja" | "swiftlint" | "rspec"
        | "rubocop" | "phpunit" | "phpstan" | "shellcheck" | "bats" | "xcodebuild" => true,
        "playwright" | "manage.py" => verb == "test",
        "python" | "python3" | "py" => {
            base(verb) == "manage.py" && rest.first().is_some_and(|word| word == "test")
        }
        "node" => has("--test"),
        "cypress" => verb == "run",
        "biome" => matches!(verb, "check" | "lint" | "ci"),
        "prettier" | "black" | "isort" => has("--check") || has("-c") || has("--check-only"),
        "next" | "astro" => matches!(verb, "build" | "lint" | "check"),
        "vite" => verb == "build",
        "turbo" | "nx" | "lerna" => {
            let target = if verb == "run" { action(rest, PACKAGE_OPTIONS).0 } else { verb };
            check_script(target)
        }
        "ruff" => verb == "check" || (verb == "format" && has("--check")),
        "go" => matches!(verb, "test" | "vet" | "build"),
        "make" | "gmake" => {
            let (target, _) = action(args, &["-C", "-f", "-j"]);
            target.is_empty() || matches!(target, "all") || check_script(target)
        }
        "just" | "task" | "rake" | "composer" => check_script(verb),
        "cmake" => has("--build"),
        "swift" | "dotnet" | "zig" => matches!(verb, "test" | "build"),
        "gradle" | "gradlew" => args.iter().any(|arg| {
            let target = arg.rsplit(':').next().unwrap_or(arg);
            matches!(target, "test" | "check" | "build" | "lint" | "assemble") || target.starts_with("compile")
        }),
        "mvn" | "mvnw" => args
            .iter()
            .any(|arg| matches!(arg.as_str(), "test" | "verify" | "package" | "compile" | "install")),
        "rails" => verb == "test",
        "mix" => matches!(verb, "test" | "compile" | "credo"),
        "deno" => matches!(verb, "test" | "check" | "lint"),
        "terraform" => verb == "validate",
        _ => false,
    }
}

fn program_words(words: &[String]) -> bool {
    let words = tool_words(words);
    let Some((name, args)) = words.split_first() else { return false };
    let (verb, rest) = action(args, &[]);
    match name.as_str() {
        "python" | "python3" | "py" | "node" | "ruby" | "php" | "tsx" | "ts-node" => {
            !inline_code(name, args) && verb.contains('.')
        }
        "cargo" | "go" | "deno" | "swift" | "dotnet" => verb == "run",
        "npm" | "pnpm" | "yarn" | "bun" => {
            verb == "start" || (verb == "run" && !action(rest, PACKAGE_OPTIONS).0.is_empty())
        }
        _ => false,
    }
}

/// The code is in the command itself (`python -Ic '...'`, `node -e '...'`) or comes from its input.
/// Options after the script belong to the script.
fn inline_code(name: &str, args: &[String]) -> bool {
    args.iter().take_while(|arg| arg.starts_with('-')).any(|arg| {
        if let Some(long) = arg.strip_prefix("--") {
            return matches!(long.split('=').next(), Some("eval" | "print"));
        }
        let letters = &arg[1..];
        letters.is_empty()
            || match name {
                "python" | "python3" | "py" => {
                    letters.contains('c') && !letters.starts_with(['W', 'X'])
                }
                "php" => letters.starts_with('r'),
                "ruby" => letters.ends_with('e'),
                _ => matches!(letters, "e" | "p" | "pe"),
            }
    })
}

/// Drops options that cannot narrow what is checked or change which program runs. A script loses all
/// its options, but keeps its other arguments: `main.py import` and `main.py export` are different.
pub(crate) fn target_words(words: &[String]) -> Vec<String> {
    let mut words = tool_words(words);
    let script = matches!(
        words.first().map(String::as_str),
        Some("python" | "python3" | "py" | "node" | "ruby" | "php" | "tsx" | "ts-node")
    ) && program_words(&words)
        && !words.iter().any(|word| word == "--test");
    if matches!(words.first().map(String::as_str), Some("python3" | "py")) {
        words[0] = "python".into();
    }
    let mut is_file = false;
    words.retain(|word| {
        // Where the output goes, in one word or in two: `>log`, `2> log`.
        let sent = word.trim_start_matches(|c: char| c.is_ascii_digit() || c == '&');
        if std::mem::take(&mut is_file) || sent.starts_with(['>', '<']) {
            is_file = sent.starts_with(['>', '<']) && sent.trim_start_matches(['>', '<', '|', '&']).is_empty();
            return false;
        }
        let harmless = matches!(
            word.as_str(),
            "-q" | "-qq" | "-v" | "-vv" | "--quiet" | "--verbose" | "--nocapture" | "--no-color" | "2>&1"
        ) || word.starts_with("--tb=")
            || word.starts_with("--color=");
        !harmless && !(script && word.starts_with('-'))
    });
    if words.last().is_some_and(|word| word == "--") {
        words.pop();
    }
    words
}

fn install_words(words: &[String]) -> bool {
    let words = tool_words(words);
    let Some((name, args)) = words.split_first() else { return false };
    let (verb, _) = action(args, PACKAGE_OPTIONS);
    match name.as_str() {
        "npm" | "pnpm" | "yarn" | "bun" => {
            matches!(verb, "install" | "i" | "ci" | "add") || (name == "yarn" && args.is_empty())
        }
        "pip" | "pip3" | "brew" | "gem" | "bundle" | "composer" | "poetry" | "apt" | "apt-get" => verb == "install",
        "uv" => matches!(verb, "sync" | "pip" | "add"),
        "cargo" => matches!(verb, "install" | "fetch" | "add" | "update"),
        "go" => matches!(verb, "get" | "mod" | "install"),
        "docker" => verb == "build",
        _ => false,
    }
}
