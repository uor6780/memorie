use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

fn memorie(home: &Path, project: &Path, args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_memorie"))
        .args(args)
        .current_dir(project)
        .env("MEMORIE_HOME", home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The process may exit without reading its input.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

#[test]
fn a_project_can_be_opened_noted_and_exported() {
    let dir = tempfile::tempdir().unwrap();
    let (home, project) = (dir.path().join("home"), dir.path().join("project"));
    fs::create_dir_all(project.join(".git")).unwrap();
    fs::create_dir(project.join("src")).unwrap();
    let run = |args: &[&str]| memorie(&home, &project.join("src"), args, "");

    assert!(run(&["open"]).status.success());
    let saved = run(&["note", "Keep", "it", "small", "--kind", "decision", "--file", "a.rs"]);
    assert!(saved.status.success(), "{saved:?}");
    let data: serde_json::Value = serde_json::from_slice(&run(&["export"]).stdout).unwrap();
    assert_eq!(data["notes"][0]["text"], "Keep it small");
    assert_eq!(data["notes"][0]["files"][0]["path"], "src/a.rs");
    let registry = fs::read_to_string(home.join("registry.json")).unwrap();
    assert_eq!(serde_json::from_str::<serde_json::Value>(&registry).unwrap()[0]["name"], "project");
    assert!(!run(&["show", "99"]).status.success());
}

#[test]
fn reading_outside_a_project_creates_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (home, folder) = (dir.path().join("home"), dir.path().join("folder"));
    fs::create_dir_all(folder.join("inside")).unwrap();
    for args in [
        vec!["status"], vec!["map"], vec!["map", "src"], vec!["search", "x"], vec!["notes"], vec!["errors"],
        vec!["show", "1"], vec!["export"], vec!["keeper"],
    ] {
        let output = memorie(&home, &folder, &args, "");
        assert!(!output.status.success(), "{args:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("no Memorie project"), "{args:?} {output:?}");
        assert!(!home.exists(), "{args:?} created a memory");
    }
    assert!(memorie(&home, &folder, &["open"], "").status.success());
    for place in [folder.clone(), folder.join("inside")] {
        for args in [["status"], ["notes"], ["map"]] {
            assert!(memorie(&home, &place, &args, "").status.success(), "{args:?} {}", place.display());
        }
    }
    assert_eq!(fs::read_dir(home.join("projects")).unwrap().count(), 1);
}

#[test]
fn hooks_never_fail() {
    let dir = tempfile::tempdir().unwrap();
    for (args, input) in [
        (vec!["hook", "claude"], "not json"),
        (vec!["hook", "codex"], ""),
        (vec!["hook", "other"], "{}"),
        (vec!["hook"], "{}"),
    ] {
        let output = memorie(&dir.path().join("home"), dir.path(), &args, input);
        assert!(output.status.success());
        assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), "{}");
    }
}

#[test]
fn any_agent_can_be_connected() {
    let dir = tempfile::tempdir().unwrap();
    let (home, project) = (dir.path().join("home"), dir.path().join("project"));
    fs::create_dir_all(project.join(".git")).unwrap();
    let run = |args: &[&str]| {
        let output = memorie(&home, &project, args, "");
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let by_hand = run(&["connect", "some-new-agent"]);
    assert!(by_hand.contains("--project") && by_hand.contains("some-new-agent"), "{by_hand}");
    assert!(run(&["agents"]).contains("codex"));
    run(&["connect", "codex"]);
    assert!(run(&["agents"]).lines().any(|line| line.starts_with("codex") && line.ends_with("  connected")));
    assert!(!run(&["guide"]).is_empty());
}

#[test]
fn the_commands_that_save_tokens_answer() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("work");
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(root.join("a.rs"), "fn one() {}\nfn two() {}\nfn three() {}\n").unwrap();
    let run = |args: &[&str], input: &str| {
        use std::io::Write;
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_memorie"))
            .args(args)
            .current_dir(&root)
            .env("HOME", dir.path())
            .env("MEMORIE_HOME", dir.path().join("data"))
            .env_remove("CLAUDE_CONFIG_DIR")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        let output = child.wait_with_output().unwrap();
        (output.status.success(), String::from_utf8(output.stdout).unwrap())
    };
    let (ok, text) = run(&["gather", "--read", "a.rs:2-2", "--search", "three"], "");
    assert!(ok && text.contains("fn two") && text.contains("fn three"), "{text}");
    let (ok, same) = run(&["gather"], r#"{"read": ["a.rs:2-2"], "search": "three"}"#);
    assert!(ok && same == text, "{same}");
    assert!(!run(&["gather"], "").0);
    assert!(run(&["usage", "--help"], "").1.contains("--simulate"));
    assert!(run(&["prefix", "--help"], "").1.contains("--undo"));
}
