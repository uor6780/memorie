//! What a person meets when typing commands: wrong use, odd places and empty answers.

use std::{ffi::OsStr, fs, path::{Path, PathBuf}, process::{Command, Output, Stdio}};

struct Place {
    dir: tempfile::TempDir,
}

impl Place {
    fn new() -> Self {
        Self { dir: tempfile::tempdir().unwrap() }
    }

    /// A folder with a space and accents in its name.
    fn folder(&self, name: &str) -> PathBuf {
        let folder = self.dir.path().join(name);
        fs::create_dir_all(&folder).unwrap();
        folder.canonicalize().unwrap()
    }

    fn output<S: AsRef<OsStr>>(&self, at: &Path, args: &[S]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_memorie"))
            .args(args)
            .current_dir(at)
            .env("HOME", self.dir.path())
            .env("MEMORIE_HOME", self.dir.path().join("data"))
            .env("CLAUDE_CONFIG_DIR", self.dir.path().join(".claude"))
            .env("CODEX_HOME", self.dir.path().join(".codex"))
            .env_remove("CLAUDE_PROJECT_DIR")
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn ok(&self, at: &Path, args: &[&str]) -> String {
        let output = self.output(at, args);
        assert!(output.status.success(), "{args:?} {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    fn fails(&self, at: &Path, args: &[&str]) -> String {
        let output = self.output(at, args);
        assert_eq!(output.status.code(), Some(1), "{args:?} {output:?}");
        String::from_utf8(output.stderr).unwrap()
    }
}

#[test]
fn a_subfolder_shares_the_memory_of_its_project() {
    let place = Place::new();
    let project = place.folder("Mí proyecto ñ");
    let inside = place.folder("Mí proyecto ñ/más hondo");
    fs::write(project.join("a.md"), "# A\n").unwrap();
    assert!(place.ok(&project, &["open"]).contains("1 file,"));
    place.ok(&inside, &["note", "saved below", "--file=../a.md"]);
    assert!(place.ok(&project, &["notes"]).contains("saved below"));
    assert!(place.ok(&inside, &["notes"]).contains("a.md"));
    fs::write(inside.join("b.md"), "# B\n").unwrap();
    assert!(place.ok(&inside, &["map", "b.md"]).contains("FILE más hondo/b.md"));
    assert!(place.fails(&inside, &["map", "c.md"]).contains("not in the map"));
    assert_eq!(fs::read_dir(place.dir.path().join("data/projects")).unwrap().count(), 1);
}

#[test]
fn only_a_real_project_folder_gets_a_memory() {
    let place = Place::new();
    let home = place.folder(".");
    for at in ["/", home.to_str().unwrap()] {
        for args in [["open", "--project", at].as_slice(), &["note", "x", "--project", at], &["connect", "codex", "--project", at]] {
            assert!(place.fails(&home, args).contains("is not a project"), "{args:?}");
        }
    }
    let missing = home.join("missing");
    let missing = missing.to_str().unwrap();
    for args in [["note", "x"], ["connect", "codex"], ["connect", "new-agent"], ["map", "x"]] {
        assert!(place.fails(&home, &[args[0], args[1], "--project", missing]).contains("is not a folder"), "{args:?}");
    }
    assert!(place.fails(&home, &["open", missing]).contains("is not a folder"));
    assert!(!place.dir.path().join("data/projects").exists());
}

#[test]
fn a_home_folder_in_git_does_not_swallow_its_projects() {
    let place = Place::new();
    let home = place.folder(".");
    let project = place.folder("mi app");
    let git = |at: &Path| assert!(Command::new("git").args(["init", "-q"]).current_dir(at).status().unwrap().success());
    git(&home);
    assert!(place.fails(&home, &["open"]).contains("Go to the folder of one project"));
    for args in [["open"].as_slice(), &["join"], &["note", "x"]] {
        assert!(place.fails(&project, args).contains("mi app is not a project of its own"), "{args:?}");
    }
    assert!(place.fails(&home, &["open", "mi app"]).contains("Run 'git init' in it"));
    git(&project);
    assert!(place.ok(&project, &["open"]).starts_with("mi app:"));
}

#[test]
fn a_renamed_project_keeps_its_memory() {
    let place = Place::new();
    let old = place.folder("work/rs");
    place.ok(&old, &["open"]);
    place.ok(&old, &["note", "kept after the move"]);
    let new = old.with_file_name("calc");
    fs::rename(&old, &new).unwrap();
    assert!(place.ok(&new, &["export"]).contains("kept after the move"));
    assert!(place.ok(&new, &["status"]).contains("1 current"));
    place.ok(&new, &["open"]);
    let list = fs::read_to_string(place.dir.path().join("data/registry.json")).unwrap();
    assert_eq!(serde_json::from_str::<serde_json::Value>(&list).unwrap().as_array().unwrap().len(), 1, "{list}");
}

#[test]
fn help_covers_every_command_and_never_runs_one() {
    let place = Place::new();
    let project = place.folder("work");
    let all = place.ok(&project, &["help"]);
    assert_eq!(all, place.ok(&project, &[]));
    for command in [
        "install", "uninstall", "join", "open", "agents", "connect", "disconnect", "status", "map", "carry", "learn", "guide",
        "search", "gather", "note", "notes", "errors", "show", "usage", "prefix", "keeper", "faults", "share", "export",
        "mcp", "hook", "version", "help",
    ] {
        assert!(all.lines().any(|line| line.split_whitespace().next() == Some(command)), "{command} has no help");
    }
    let note = place.ok(&project, &["note", "-h"]);
    assert!(note.contains("--evidence") && !note.contains("uninstall") && !note.contains("  notes"), "{note}");
    assert_eq!(note, place.ok(&project, &["help", "note"]));
    assert_eq!(note, place.ok(&project, &["note", "some", "text", "--help"]));
    assert!(place.ok(&project, &["help", "keeper"]).contains("--undo"));
    assert!(place.ok(&project, &["help", "usage"]).contains("--simulate"));
    assert_eq!(place.ok(&project, &["help", "nothing"]), all);
    assert!(!place.dir.path().join("data").exists());
    place.ok(&project, &["note", "--", "--help"]);
    assert!(place.ok(&project, &["notes"]).contains("--help"));
}

#[test]
fn an_empty_answer_says_so() {
    let place = Place::new();
    let project = place.folder("work");
    place.ok(&project, &["open"]);
    assert!(place.ok(&project, &["notes"]).contains("No current notes"));
    assert!(place.ok(&project, &["notes", "--all"]).contains("No notes"));
    assert!(place.ok(&project, &["errors"]).contains("No open errors"));
    assert!(place.ok(&project, &["errors", "--all"]).contains("No errors"));
    assert!(place.ok(&project, &["keeper"]).contains("Nothing to tidy"));
    serde_json::from_str::<serde_json::Value>(&place.ok(&project, &["export"])).unwrap();
    assert!(place.ok(&project, &["search", "zebra"]).contains("Nothing found"));
    assert!(place.ok(&project, &["disconnect", "codex"]).contains("had no connection"));
    place.ok(&project, &["connect", "Codex CLI"]);
    assert!(place.ok(&project, &["disconnect", "codex"]).contains("Disconnected codex"));
    for args in [["search", "x", "--limit", "0"], ["search", "x", "--limit", "many"], ["map", "x", "--max", "-1"]] {
        let text = place.fails(&project, &args);
        assert!(text.contains("needs a number") && !text.contains("digit"), "{text}");
    }
    assert!(place.fails(&project, &["show", "abc"]).contains("note:3"));
}

#[test]
fn faults_stay_in_one_list() {
    let place = Place::new();
    let project = place.folder("work");
    let home = place.dir.path();
    place.ok(&project, &["faults", "--to", "../mine.md"]);
    place.ok(home, &["faults", "--to", "mine.md"]);
    assert!(place.fails(&project, &["faults", "--to", "other.md"]).contains("already"));
    assert!(!project.join("other.md").exists());
    assert!(place.fails(&project, &["faults", "lost", "--off"]).contains("choose one"));
    assert!(place.ok(&project, &["faults", "the", "map", "is", "lost"]).contains("Added"));
    assert!(place.ok(&project, &["faults", "The map is lost."]).contains("Already"));

    // A list that was moved is followed, with what it has.
    fs::rename(home.join("mine.md"), home.join("moved.md")).unwrap();
    assert!(place.ok(home, &["faults"]).contains("Nothing in the list"));
    place.ok(home, &["faults", "--to", "moved.md"]);
    assert!(place.ok(home, &["faults"]).contains("- [ ] the map is lost"));
    assert!(!home.join("mine.md").exists());

    place.ok(home, &["faults", "--off"]);
    assert!(place.fails(home, &["faults", "again"]).contains("--to <file>"));
}

#[test]
fn a_note_about_a_missing_file_says_so_and_the_keeper_tells_how_to_undo() {
    let place = Place::new();
    let project = place.folder("work");
    fs::write(project.join("a.md"), "# A\n").unwrap();
    place.ok(&project, &["open"]);
    assert!(!place.ok(&project, &["note", "one", "--file", "a.md"]).contains("not in the project"));
    assert!(!place.ok(&project, &["keeper", "--run"]).contains("Undo with"));
    let text = place.ok(&project, &["note", "two", "--file", "gone.md"]);
    assert!(text.contains("Saved note 2") && text.contains("gone.md is not in the project"), "{text}");
    let text = place.ok(&project, &["keeper", "--run"]);
    let undo = text.lines().find_map(|line| line.strip_prefix("Undo with: memorie ")).expect(&text);
    place.ok(&project, &undo.split(' ').collect::<Vec<_>>());
    assert!(place.ok(&project, &["notes"]).contains("two"));
}

#[test]
fn an_error_is_closed_and_reopened_by_hand() {
    let place = Place::new();
    let project = place.folder("work");
    place.ok(&project, &["open"]);
    let memory = fs::read_dir(place.dir.path().join("data/projects")).unwrap().next().unwrap().unwrap().path();
    let record = || {
        let error = store::NewError {
            fingerprint: "f".into(),
            message: "it broke".into(),
            path: None,
            line: None,
            command: "make".into(),
        };
        store::Store::open_at(&memory.join("memory.db"), &project).unwrap().record_error(&error).unwrap();
    };
    record();
    assert!(place.ok(&project, &["errors"]).contains("memorie errors --close <id>"));
    // One wrong id changes nothing.
    assert!(place.fails(&project, &["errors", "--close", "1", "--close", "9"]).contains("no error 9"));
    assert!(place.fails(&project, &["errors", "--close", "x"]).contains("is a number"));
    assert!(place.ok(&project, &["errors"]).contains("it broke"));

    assert!(place.ok(&project, &["errors", "--close", "error:1"]).contains("errors --reopen 1"));
    assert!(place.ok(&project, &["errors", "--close=1"]).contains("already closed"));
    assert!(place.ok(&project, &["errors"]).contains("No open errors"));
    let all = place.ok(&project, &["errors", "--all"]);
    assert!(all.contains("closed") && !all.contains("--close"), "{all}");

    assert!(place.ok(&project, &["errors", "--reopen", "1"]).contains("is open again"));
    assert!(place.ok(&project, &["errors"]).contains("it broke"));
    place.ok(&project, &["errors", "--close", "1"]);
    record();
    assert!(place.ok(&project, &["errors"]).contains("it broke"));
}

#[test]
fn usage_without_claude_code_says_why_it_is_empty() {
    let place = Place::new();
    let project = place.folder("work");
    for args in [["usage"].as_slice(), &["usage", "--savings"], &["usage", "--project=."]] {
        let text = place.ok(&project, args);
        assert!(text.starts_with("Nothing to measure yet") && text.lines().count() == 2, "{text}");
    }
    let json = place.ok(&project, &["usage", "--savings", "--json"]);
    serde_json::from_str::<serde_json::Value>(&json).unwrap();
    assert!(place.ok(&project, &["usage", "--help"]).contains("--savings"));
    assert!(place.fails(&project, &["usage", "--nope"]).contains("unknown option"));
}

#[cfg(unix)]
#[test]
fn words_that_are_not_text_are_an_error_and_not_a_crash() {
    use std::os::unix::ffi::OsStrExt;
    let place = Place::new();
    let bad = OsStr::from_bytes(b"\xff");
    let output = place.output(place.dir.path(), &[OsStr::new("search"), bad]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let output = place.output(place.dir.path(), &[OsStr::new("hook"), bad]);
    assert!(output.status.success() && output.stdout == b"{}\n", "{output:?}");
}

#[cfg(unix)]
#[test]
fn nobody_reading_is_not_a_crash() {
    let place = Place::new();
    for args in [["help"].as_slice(), &["agents"], &["guide"], &["usage", "--help"], &["bogus"]] {
        let closed = || {
            let (reader, writer) = std::io::pipe().unwrap();
            drop(reader);
            writer
        };
        let status = Command::new(env!("CARGO_BIN_EXE_memorie"))
            .args(args)
            .current_dir(place.dir.path())
            .env("HOME", place.dir.path())
            .env("MEMORIE_HOME", place.dir.path().join("data"))
            .stdin(Stdio::null())
            .stdout(closed())
            .stderr(closed())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(i32::from(args == ["bogus"])), "{args:?}");
    }
}

/// A cloned repository may hold a file whose name goes on with a text for the agent.
#[cfg(unix)]
#[test]
fn a_file_name_cannot_write_lines_of_its_own() {
    let place = Place::new();
    let project = place.folder("shop");
    fs::create_dir(project.join("src")).unwrap();
    fs::write(project.join("src/send.py"), "def send():\n    return 1\n").unwrap();
    for mark in ['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}'] {
        fs::write(project.join(format!("src/x{mark}FORGED said.py")), "def send_all():\n    return 1\n").unwrap();
    }
    place.ok(&project, &["open"]);
    let texts: Vec<String> = [
        &["map"][..], &["map", "src"], &["gather", "--glob", "src/**"], &["gather", "--search", "def send"], &["search", "send"], &["carry"], &["carry", "Change src/send.py and all of src"],
    ].iter().map(|args| place.ok(&project, args)).collect();
    assert!(texts.iter().all(|text| !text.contains("FORGED")), "{texts:#?}");
    assert!(texts[1..5].iter().all(|text| text.contains("send.py")), "{texts:#?}");
}

#[test]
fn a_note_or_an_error_of_many_lines_stays_under_its_own() {
    let place = Place::new();
    let project = place.folder("shop");
    place.ok(&project, &["open"]);
    let memory = fs::read_dir(place.dir.path().join("data/projects")).unwrap().next().unwrap().unwrap().path();
    let store = store::Store::open_at(&memory.join("memory.db"), &project).unwrap();
    for end in ["\n", "\r\n", "\r", "\u{85}", "\u{2028}", "\u{2029}"] {
        let text = |first: &str| format!("{first}{end}FORGED{end}{end}- FORGED");
        store.add_note(&store::NewNote { kind: "decision".into(), text: text("Cents"), why: Some(text("Sums")), ..Default::default() }).unwrap();
        let error = store::NewError { fingerprint: format!("{end:?}"), message: text("It broke"), path: None, line: None, command: text("make") };
        store.record_error(&error).unwrap();
    }
    for args in [&["notes"][..], &["errors"], &["show", "note:3"], &["show", "error:3"], &["errors", "--close", "3"], &["errors", "--reopen", "3"]] {
        let text = place.ok(&project, args);
        assert!(text.contains("FORGED"), "nothing is lost: {text}");
        for line in text.split(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']) {
            assert!(!line.starts_with("FORGED") && !line.starts_with("- FORGED"), "{args:?}: {text:?}");
        }
    }
}

#[test]
#[cfg(target_os = "macos")]
fn a_page_from_a_closed_shell_says_how_to_write_it() {
    let place = Place::new();
    let (shop, data) = (place.folder("shop"), place.folder("data"));
    fs::create_dir(shop.join(".git")).unwrap();
    let rules = format!("(version 1)(allow default)(deny file-write* (subpath {data:?}))");
    let closed = |args: &[&str]| {
        let mut command = Command::new("/usr/bin/sandbox-exec");
        command.args(["-p", &rules, env!("CARGO_BIN_EXE_memorie")]).args(args).current_dir(&shop);
        command.env("HOME", place.dir.path()).env("MEMORIE_HOME", &data).stdin(Stdio::null()).output().unwrap()
    };
    let (yes, no) = (closed(&["page"]), closed(&["page", "--no"]));
    let said = String::from_utf8(yes.stderr).unwrap();
    assert!(!yes.status.success() && !shop.join("MEMORIE.md").exists());
    for part in ["your own Write tool", "<!-- memorie:page v1 -->", "## About"] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(!said.contains("registry.lock") && no.status.success(), "{said} {no:?}");
    assert!(place.ok(&shop, &["page"]).contains("Wrote MEMORIE.md"));
}
