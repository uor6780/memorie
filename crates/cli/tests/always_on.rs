//! Hooks in the person's own settings run in every folder. Real projects join by themselves.

use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn memorie(data: &Path, folder: &Path, args: &[&str], input: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_memorie"))
        .args(args)
        .current_dir(folder)
        .env("MEMORIE_HOME", data)
        .env("HOME", data.parent().unwrap())
        .env_remove("CLAUDE_PROJECT_DIR")
        .env_remove("MEMORIE_KEEPER")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
}

fn say(data: &Path, folder: &Path, prompt: &str) -> String {
    let input = json!({"hook_event_name": "UserPromptSubmit", "session_id": "s1", "cwd": folder, "prompt": prompt});
    memorie(data, folder, &["hook", "claude"], &input.to_string())
}

fn listed(data: &Path) -> Vec<PathBuf> {
    let Ok(bytes) = fs::read(data.join("registry.json")) else { return Vec::new() };
    let list: Value = serde_json::from_slice(&bytes).unwrap();
    list.as_array().unwrap().iter().map(|item| item["root"].as_str().unwrap().into()).collect()
}

fn project(home: &Path, name: &str) -> PathBuf {
    let root = home.join(name);
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("src/cart.rs"), "pub fn cart_total() {}\n").unwrap();
    fs::canonicalize(root).unwrap()
}

fn prompts(data: &Path, root: &Path) -> usize {
    let export: Value = serde_json::from_str(&memorie(data, root, &["export"], "")).unwrap();
    export["events"].as_array().unwrap().iter().filter(|event| event["kind"] == "prompt").count()
}

#[test]
fn a_chat_in_a_project_adds_and_indexes_it() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let root = project(dir.path(), "shop");
    say(&data, &root.join("src"), "hello");
    assert_eq!(listed(&data), std::slice::from_ref(&root));
    // Another process reads the files.
    let start = Instant::now();
    while !memorie(&data, &root, &["search", "cart_total"], "").contains("src/cart.rs") {
        assert!(start.elapsed() < Duration::from_secs(10), "the project was never indexed");
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_question_elsewhere_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let plain = dir.path().join("notes");
    fs::create_dir(&plain).unwrap();
    // Some people keep their home folder in Git.
    fs::create_dir(dir.path().join(".git")).unwrap();
    // It only hears how a new project begins.
    assert!(say(&data, dir.path(), "hello").contains("a folder of its own"));
    assert!(say(&data, &plain, "hello").contains("This is a new project"));
    for folder in [Path::new("/"), Path::new("/usr/bin")] {
        assert_eq!(say(&data, folder, "hello").trim(), "{}", "{}", folder.display());
    }
    assert!(!data.exists());
}

#[test]
fn a_repository_in_the_temporary_folder_is_not_a_project() {
    let kept = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let passing = tempfile::tempdir().unwrap();
    let data = kept.path().join("data");
    assert_eq!(say(&data, &project(passing.path(), "clone"), "hello").trim(), "{}");
    assert!(!data.exists());
}

#[test]
fn a_forgotten_project_stays_out_until_it_joins() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let root = project(dir.path(), "shop");
    memorie(&data, &root, &["open"], "");
    // What 'Forget this project' leaves behind.
    let id = store::project_id(&root);
    fs::remove_dir_all(data.join("projects").join(&id)).unwrap();
    fs::write(data.join("registry.json"), "[]").unwrap();
    fs::write(data.join("ignored.json"), json!([id]).to_string()).unwrap();

    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "memory_map", "arguments": {}}});
    let call = format!("{call}\n");
    assert_eq!(say(&data, &root, "hello").trim(), "{}");
    assert!(memorie(&data, &root, &["mcp"], &call).contains("asked Memorie to forget"));
    assert!(listed(&data).is_empty() && !data.join("projects").join(&id).exists());

    memorie(&data, &root, &["join", "--agent", "claude"], "");
    say(&data, &root, "hello");
    assert_eq!(listed(&data), std::slice::from_ref(&root));
    assert_eq!(prompts(&data, &root), 1);
    assert!(memorie(&data, &root, &["mcp"], &call).contains("cart.rs"));
}

#[test]
fn hooks_at_both_levels_handle_each_event_once() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let root = project(dir.path(), "shop");
    memorie(&data, &root, &["connect", "claude"], "");
    for turn in 0..5 {
        thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| say(&data, &root, &format!("question {turn}")));
            }
        });
    }
    assert_eq!(prompts(&data, &root), 5);
}
