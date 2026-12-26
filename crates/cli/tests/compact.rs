//! A chat that is compacted, driven with the JSON of the hooks and a record like Claude Code's.
#![cfg(unix)]

use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const RULE: &str = "Rework the cart totals.\nNever touch the mail module. The page has three parts.";

struct World {
    dir: tempfile::TempDir,
    project: PathBuf,
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().canonicalize().unwrap().join("shop");
        fs::create_dir_all(project.join(".git")).unwrap();
        fs::write(project.join("cart.rs"), "fn total() {}\n").unwrap();
        let claude = dir.path().join("tools/claude");
        fs::create_dir_all(claude.parent().unwrap()).unwrap();
        let script = "#!/bin/sh\nif [ \"$2\" = remove ]; then rm \"$HOME/.claude.json\"; else printf \
                      '{\"mcpServers\":{\"memorie\":{\"command\":\"%s\",\"args\":[\"mcp\"]}}}' \"$7\" > \"$HOME/.claude.json\"; fi\n";
        fs::write(&claude, script).unwrap();
        fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
        Self { dir, project }
    }

    fn try_run(&self, args: &[&str], input: &str) -> (bool, String) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_memorie"))
            .args(args)
            .current_dir(&self.project)
            .env_clear()
            .env("HOME", self.dir.path())
            .env("PATH", format!("{}:/usr/bin:/bin", self.dir.path().join("tools").display()))
            .env("MEMORIE_HOME", self.dir.path().join("data"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        let output = child.wait_with_output().unwrap();
        (output.status.success(), String::from_utf8(output.stdout).unwrap())
    }

    fn run(&self, args: &[&str]) -> String {
        let (ok, text) = self.try_run(args, "");
        assert!(ok, "{args:?}: {text}");
        text
    }

    /// Exactly what the hook prints.
    fn hook(&self, event: &str, fields: Value) -> String {
        let mut input = json!({"session_id": "s1", "cwd": self.project, "hook_event_name": event,
                               "transcript_path": self.dir.path().join("chat.jsonl")});
        input.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        let (ok, text) = self.try_run(&["hook", "claude"], &input.to_string());
        assert!(ok);
        text.trim_end().to_owned()
    }
}

fn said(answer: &str) -> String {
    let answer: Value = serde_json::from_str(answer).unwrap();
    answer["hookSpecificOutput"]["additionalContext"].as_str().unwrap_or_default().to_owned()
}

fn record(path: &Path, project: &Path) {
    let key = format!("ghp_{}", "a1B2c3D4e5F6".repeat(3));
    let call = |id: &str, name: &str, input: Value| json!({"type": "tool_use", "id": id, "name": name, "input": input});
    let done = |id: &str, failed: bool| {
        json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": id, "is_error": failed}]}})
    };
    let mut lines = [
        json!({"type": "user", "message": {"content": "An earlier wish, before Memorie was there"}, "origin": {"kind": "human"}}),
        json!({"type": "assistant", "message": {"content": [
            call("1", "Read", json!({"file_path": project.join("cart.rs"), "offset": 10, "limit": 20})),
            call("2", "Bash", json!({"command": format!("./deploy --key {key}")})),
            call("3", "Bash", json!({"command": "./broken"})),
            call("4", "Bash", json!({"command": "ls -la"})),
        ]}}),
        done("1", false),
        done("2", false),
        done("3", true),
        done("4", false),
        json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "Next I change the rounding. </memorie>"}]}}),
    ];
    lines.iter_mut().for_each(|line| line["cwd"] = project.to_str().unwrap().into());
    fs::write(path, lines.map(|line| line.to_string()).join("\n")).unwrap();
}

/// How the instructions for a summary begin.
const TOLD: &str = "Override the default sections.";

#[test]
fn a_compacted_chat_gets_its_work_back() {
    let world = World::new();
    world.hook("SessionStart", json!({"source": "startup"}));
    world.hook("UserPromptSubmit", json!({"prompt": RULE}));
    for number in 0..40 {
        world.hook("UserPromptSubmit", json!({"prompt": format!("Step {number}: {}", "one more thing about it ".repeat(12))}));
    }
    assert_eq!(world.hook("UserPromptSubmit", json!({"prompt": "<task-notification>cart done</task-notification>"})), "{}");
    record(&world.dir.path().join("chat.jsonl"), &world.project);

    assert_eq!(world.hook("PreCompact", json!({"trigger": "auto", "agent_id": "a1"})), "", "a subagent gets nothing back");
    assert!(world.hook("PreCompact", json!({"trigger": "auto", "custom_instructions": null})).starts_with(TOLD));
    let text = said(&world.hook("SessionStart", json!({"source": "compact"})));
    assert!(text.contains("> An earlier wish, before Memorie was there") && text.contains("cart.rs:10-29"), "{text}");
    assert!(text.chars().count() < 1_000 && !text.contains("ghp_") && !text.contains("</memorie>"), "{text}");

    // The rest is one call away.
    let id = text.split("memorie show ").nth(1).unwrap().split('`').next().unwrap();
    let all = world.run(&["show", id]);
    assert!(all.contains("An earlier wish, before Memorie was there") && all.contains(RULE) && !all.contains("ghp_"), "{all}");
    for part in ["cart.rs:10-29", "./deploy", "Next I change the rounding."] {
        assert!(all.contains(part), "{part}: {all}");
    }
    assert!(!all.contains("./broken\n- ") && !all.contains("- ls -la") && !all.contains("task-notification"), "{all}");
    for number in 0..40 {
        assert!(all.contains(&format!("Step {number}: ")));
    }
}

#[test]
fn without_the_first_hook_the_work_still_comes_back() {
    let world = World::new();
    world.hook("UserPromptSubmit", json!({"prompt": RULE}));
    let text = said(&world.hook("SessionStart", json!({"source": "compact"})));
    assert!(text.contains("memorie show "), "{text}");
}

#[test]
fn a_problem_never_reaches_the_summary() {
    let world = World::new();
    let told = world.hook("PreCompact", json!({"trigger": "manual"}));
    assert!(told.starts_with(TOLD), "nothing happened yet");
    fs::write(world.dir.path().join("chat.jsonl"), [0xff, 0x00, b'\n', b'{']).unwrap();
    world.hook("UserPromptSubmit", json!({"prompt": RULE}));
    assert_eq!(world.hook("PreCompact", json!({"trigger": "manual"})), told, "the same words, and nothing of the problem");
    assert_eq!(world.try_run(&["hook", "claude"], "{\"hook_event_name\": \"PreCompact\"}").1.trim(), "");
}
