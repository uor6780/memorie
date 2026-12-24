//! The person's one list of Memorie's own faults, through the real program.

use serde_json::{Value, json};
use std::{fs, io::Write, path::Path, process::{Command, Stdio}, thread};

fn run(dir: &Path, args: &[&str], input: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_memorie"))
        .args(args)
        .current_dir(dir)
        .env("MEMORIE_HOME", dir.join("data"))
        .env("HOME", dir)
        .env_remove("CLAUDE_PROJECT_DIR")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
}

fn ask(dir: &Path, method: &str, params: Value) -> Value {
    let line = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    serde_json::from_str(run(dir, &["mcp"], &format!("{line}\n")).trim()).unwrap()
}

fn tools(dir: &Path) -> String {
    ask(dir, "tools/list", json!({}))["result"].to_string()
}

#[test]
fn nobody_sees_the_list_until_it_is_turned_on() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    assert!(!tools(dir).contains("memory_fault"));
    assert!(!ask(dir, "initialize", json!({}))["result"].to_string().contains("memory_fault"));
    let answer = ask(dir, "tools/call", json!({ "name": "memory_fault", "arguments": { "text": "x" } }));
    assert_eq!(answer["error"]["code"], -32602);
    assert!(run(dir, &["faults"], "").starts_with("Off."));
    run(dir, &["hook", "claude"], "not json");
    assert!(!dir.join("data/faults.path").exists());
}

#[test]
fn every_chat_writes_in_the_same_list_without_copies() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let list = dir.join("mine/faults.md");
    run(dir, &["faults", "--to", list.to_str().unwrap()], "");
    run(dir, &["faults", "--to", list.to_str().unwrap()], "");
    assert!(tools(dir).contains("memory_fault"));
    assert!(ask(dir, "initialize", json!({}))["result"].to_string().contains("memory_fault"));
    thread::scope(|scope| {
        for n in 0..24 {
            scope.spawn(move || {
                // Three chats find each of the first eight, and half of them say it with other spaces and capitals.
                let name = ["alpha", "beta", "gamma", "delta", "kappa", "sigma", "omega", "theta"][n % 8];
                let text = if n % 2 == 0 { format!("Map loses {name}") } else { format!("map  loses {name}.") };
                if n % 3 == 0 {
                    run(dir, &["faults", &text], "");
                } else {
                    let answer = ask(dir, "tools/call", json!({ "name": "memory_fault", "arguments": { "text": text } }));
                    assert_eq!(answer["result"]["isError"], false, "{answer}");
                }
            });
        }
    });
    let text = fs::read_to_string(&list).unwrap();
    assert_eq!(text.lines().filter(|line| line.starts_with("- [ ] ")).count(), 8, "{text}");
    assert_eq!(text.matches("# Memorie faults").count(), 1);

    // A fault that comes back after its fix is open again.
    fs::write(&list, text.replace("- [ ] ", "- [x] ")).unwrap();
    assert!(run(dir, &["faults", "Map loses alpha"], "").contains("Added"));
    // A hook that fails says nothing to the agent and leaves a line here.
    assert_eq!(run(dir, &["hook", "claude"], "not json").trim(), "{}");
    let text = fs::read_to_string(&list).unwrap();
    assert!(text.contains("- [ ] hook: "), "{text}");

    run(dir, &["faults", "--off"], "");
    assert!(!tools(dir).contains("memory_fault") && list.exists());
}
