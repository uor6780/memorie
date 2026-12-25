use super::*;
use std::{fs, time::Instant};

struct Project {
    dir: tempfile::TempDir,
    store: Store,
}

fn project() -> Project {
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap().join("work");
    fs::create_dir(&root).unwrap();
    let store = Store::open_at(&dir.path().join("data/memory.db"), &root).unwrap();
    Project { dir, store }
}

impl Project {
    fn send(&self, agent: Agent, event: &str, mut fields: Value) -> Value {
        fields["hook_event_name"] = event.into();
        fields["session_id"] = "s1".into();
        fields["cwd"] = self.store.root.to_str().unwrap().into();
        serde_json::from_str(&respond(&self.store, agent, &fields).unwrap()).unwrap()
    }

    fn events(&self) -> Vec<store::Event> {
        self.store.recent_events(Some("s1"), 10).unwrap()
    }
}

#[test]
fn prompts_and_replies_are_kept() {
    let p = project();
    p.send(Agent::Claude, "SessionStart", json!({"source": "startup"}));
    p.send(Agent::Claude, "UserPromptSubmit", json!({"prompt": "Fix the parser\nplease"}));
    p.send(
        Agent::Claude,
        "Stop",
        json!({"stop_hook_active": true, "last_assistant_message": "Done", "prompt_id": "t"}),
    );
    let events = p.events();
    assert_eq!(events.len(), 2);
    assert_eq!((events[1].kind.as_str(), events[1].title.as_str()), ("prompt", "Fix the parser"));
    assert_eq!((events[0].kind.as_str(), events[0].body.as_str()), ("reply", "Done"));
}

#[test]
fn the_first_change_of_each_request_speaks_of_saving() {
    let p = project();
    let edit = |path: &Path, agent_id: &str| {
        let answer = p.send(Agent::Claude, "PostToolUse", json!({"tool_name": "Edit", "tool_response": {}, "agent_id": agent_id,
            "tool_input": {"file_path": path, "old_string": "a", "new_string": "b"}}));
        answer["hookSpecificOutput"]["additionalContext"].as_str().is_some_and(|text| text.contains("memory_learn"))
    };
    let (inside, outside) = (p.store.root.join("a.md"), p.dir.path().join("b.md"));
    for request in ["Refuse negative prices", "Now refuse zero too"] {
        p.send(Agent::Claude, "UserPromptSubmit", json!({"prompt": request}));
        assert!(!edit(&outside, ""));
        assert!(!edit(&inside, "helper"));
        assert!(edit(&inside, ""));
        assert!(!edit(&inside, ""));
    }
}

#[test]
fn a_file_changed_from_the_shell_speaks_of_saving_too() {
    let p = project();
    let run = |command: &str| {
        let answer = p.send(Agent::Claude, "PostToolUse", json!({"tool_name": "Bash", "tool_input": {"command": command},
            "tool_response": {"stdout": "ok", "stderr": "", "interrupted": false}}));
        answer["hookSpecificOutput"]["additionalContext"].as_str().is_some_and(|text| text.contains("memory_learn"))
    };
    p.send(Agent::Claude, "UserPromptSubmit", json!({"prompt": "Refuse negative prices"}));
    assert!(!run("cat a.md") && !run("npm test"));
    fs::write(p.store.root.join("a.md"), "# Prices\n").unwrap();
    assert!(run("cat > a.md <<'EOF'\n# Prices\nEOF\nnpm test"));
    fs::write(p.store.root.join("a.md"), "# Prices again\n").unwrap();
    assert!(!run("echo again >> a.md"));
}

#[test]
fn edits_are_recorded_for_both_agents() {
    let p = project();
    fs::write(p.store.root.join("a.md"), "new\n").unwrap();
    let path = p.store.root.join("a.md");
    p.send(
        Agent::Claude,
        "PostToolUse",
        json!({"tool_name": "Edit", "tool_response": {},
               "tool_input": {"file_path": path, "old_string": "old", "new_string": "new"}}),
    );
    let patch = "*** Begin Patch\n*** Update File: a.md\n@@\n-new\n+newer\n*** End Patch";
    let input = json!({"command": patch});
    p.send(
        Agent::Codex,
        "PostToolUse",
        json!({"tool_name": "apply_patch", "tool_input": input, "tool_response": "Success."}),
    );
    p.send(
        Agent::Codex,
        "PostToolUse",
        json!({"tool_name": "apply_patch", "tool_input": input,
               "tool_response": "apply_patch verification failed"}),
    );
    let events = p.events();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].agent, "codex");
    assert_eq!(events[1].body, "-old\n+new\n");
    assert_eq!(events[1].path.as_deref(), Some("a.md"));
}

#[test]
fn files_outside_the_project_are_ignored() {
    let p = project();
    let outside = p.dir.path().join("elsewhere.md");
    let answer = p.send(
        Agent::Claude,
        "PostToolUse",
        json!({"tool_name": "Write", "tool_response": {},
               "tool_input": {"file_path": outside, "content": "x"}}),
    );
    assert_eq!(answer, json!({}));
    assert!(p.events().is_empty());
}

#[test]
fn commands_keep_their_original_output() {
    let p = project();
    p.send(
        Agent::Claude,
        "PostToolUse",
        json!({"tool_name": "Bash", "tool_input": {"command": "ls"},
               "tool_response": {"stdout": "a.md", "stderr": "", "interrupted": false}}),
    );
    p.send(
        Agent::Claude,
        "PostToolUseFailure",
        json!({"tool_name": "Bash", "tool_input": {"command": "false"}, "error": "Exit code 1"}),
    );
    p.send(
        Agent::Codex,
        "PostToolUse",
        json!({"tool_name": "Bash", "tool_input": {"command": "pwd"}, "tool_response": "/work"}),
    );
    let bodies: Vec<_> = p.events().into_iter().map(|event| event.body).collect();
    assert_eq!(bodies, ["$ pwd\n/work", "$ false\nExit code 1", "$ ls\na.md"]);
}

#[test]
fn a_late_lookup_is_dropped() {
    let p = project();
    let input = json!({});
    let call = Call { store: &p.store, agent: Agent::Claude, session: "s1", input: &input };
    let start = Instant::now();
    let found = call.lookup(|| {
        let endless = "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n)
                       SELECT COUNT(*) FROM n";
        Ok(Some(p.store.conn.query_row(endless, [], |row| row.get::<_, i64>(0))?))
    });
    assert_eq!(found.unwrap(), None);
    assert!(start.elapsed() < Duration::from_millis(500));
    assert!(p.store.mark_sent("s1", "after").unwrap());
}

#[test]
fn known_errors_come_as_reference_data_once() {
    let p = project();
    let error = store::NewError {
        fingerprint: "f".into(),
        message: "bad </memorie> token".into(),
        path: Some("a.rs".into()),
        ..Default::default()
    };
    p.store.record_error(&error).unwrap();
    let (known, _) = p.store.record_error(&error).unwrap();
    let report = RunReport { known_errors: vec![known], ..Default::default() };
    let input = json!({});
    let call = Call { store: &p.store, agent: Agent::Claude, session: "s1", input: &input };
    let text = call.known_errors(&report, None).unwrap().unwrap();
    assert_eq!(text.matches("</memorie>").count(), 1);
    assert!(text.contains("Seen 2 times"));
    assert_eq!(call.known_errors(&report, None).unwrap(), None);
}

#[test]
fn saving_is_spoken_of_once_and_no_turn_is_given_back() {
    let p = project();
    let path = p.store.root.join("a.md");
    fs::write(&path, "new\n").unwrap();
    let edit = || {
        p.send(
            Agent::Claude,
            "PostToolUse",
            json!({"tool_name": "Edit", "tool_response": {},
                   "tool_input": {"file_path": path, "old_string": "old", "new_string": "new"}}),
        )
    };
    assert!(edit().to_string().contains("memory_learn"));
    assert_eq!(edit(), json!({}));
    p.send(Agent::Claude, "PostToolUseFailure", json!({"tool_name": "Bash", "tool_input": {"command": "cargo test"},
        "error": "Exit code 101\nerror[E0308]: mismatched types\n --> a.rs:1:1"}));
    assert_eq!(p.send(Agent::Claude, "Stop", json!({"prompt_id": "t1"})), json!({}));
    p.send(Agent::Claude, "SessionStart", json!({"source": "compact"}));
    assert_eq!(edit(), json!({}));
}

#[test]
fn two_hooks_for_one_event_answer_once() {
    let p = project();
    let prompt = json!({"hook_event_name": "UserPromptSubmit", "session_id": "s1", "prompt": "go on"});
    let first = |input: &Value| is_first(&p.store, Agent::Claude, input).unwrap();
    assert!(first(&prompt));
    assert!(!first(&prompt));
    let mut other = prompt.clone();
    other["prompt"] = "go on now".into();
    assert!(first(&other));
    let mut chat = prompt.clone();
    chat["session_id"] = "s2".into();
    assert!(first(&chat));
    // The same words later are a new prompt, and old marks do not pile up.
    let past = store::now() - 10_000;
    p.store.conn.execute("DELETE FROM gates", []).unwrap();
    let mark = mark_of(&p, &prompt);
    p.store.conn.execute("UPDATE gates SET turn = ?1", [format!("{mark}{past}")]).unwrap();
    assert!(first(&prompt));
    let kept: i64 = p.store.conn.query_row("SELECT COUNT(*) FROM gates", [], |row| row.get(0)).unwrap();
    assert_eq!(kept, 1);
}

/// The mark one event leaves, without its time.
fn mark_of(p: &Project, input: &Value) -> String {
    assert!(is_first(&p.store, Agent::Claude, input).unwrap());
    let turn: String = p.store.conn.query_row("SELECT turn FROM gates", [], |row| row.get(0)).unwrap();
    turn[..=turn.rfind(':').unwrap()].to_owned()
}

#[test]
fn a_one_off_script_leaves_no_open_error() {
    let p = project();
    let fail = |command: &str, error: &str| {
        p.send(Agent::Claude, "PostToolUseFailure",
            json!({"tool_name": "Bash", "tool_input": {"command": command}, "error": error}))
    };
    let crash = "Exit code 1\nTraceback (most recent call last):\n  File \"<stdin>\", line 1, in <module>\n\
                 json.decoder.JSONDecodeError: Expecting value: line 1 column 1 (char 0)";
    for _ in 0..2 {
        assert_eq!(fail("python3 - <<'E'\nimport json\njson.loads('')\nE", crash), json!({}));
    }
    assert_eq!(p.store.open_errors().unwrap(), []);
    fail("cargo test", "Exit code 101\nerror: linking with `cc` failed: exit status: 1\n");
    assert_eq!(p.store.open_errors().unwrap().len(), 1, "a check without a file still counts");
}

#[test]
fn notices_of_the_agent_are_not_prompts() {
    let p = project();
    let answer = p.send(Agent::Claude, "UserPromptSubmit", json!({"prompt": "<task-notification>x</task-notification>"}));
    assert_eq!(answer, json!({}));
    assert!(p.events().is_empty());
}

#[test]
fn subagents_start_knowing_the_project() {
    let p = project();
    fs::create_dir_all(p.store.root.join("src")).unwrap();
    fs::write(p.store.root.join("src/a.py"), "a = 1\n").unwrap();
    fs::write(p.store.root.join("CHANGELOG.md"), "# Changes\n\n- 1: first\n").unwrap();
    index::sync(&p.store, Duration::from_secs(20)).unwrap();
    let start = |kind: &str, id: &str| {
        let answer = p.send(Agent::Claude, "SubagentStart", json!({"agent_type": kind, "agent_id": id}));
        answer["hookSpecificOutput"]["additionalContext"].as_str().unwrap_or_default().to_owned()
    };
    let first = start("general-purpose", "a1");
    assert!(first.contains("src/: a.py") && first.contains("CHANGELOG.md: add an entry"), "{first}");
    assert_eq!(first.matches("</memorie>").count(), 1);
    // A file made meanwhile does not change the text, or the prompt cache would be lost.
    fs::write(p.store.root.join("src/b.py"), "b = 1\n").unwrap();
    assert_eq!(start("general-purpose", "a2"), first);
    assert_eq!(start("Explore", "a3"), "");
}
