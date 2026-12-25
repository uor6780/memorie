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
        "install", "uninstall", "join", "open", "agents", "connect", "disconnect", "status", "map", "learn", "guide",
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
