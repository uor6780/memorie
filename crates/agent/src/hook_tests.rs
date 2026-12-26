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
fn changes_ask_for_nothing_and_no_turn_is_given_back() {
    let p = project();
    let path = p.store.root.join("a.md");
    fs::write(p.store.root.join("before.md"), "An old file\n").unwrap();
    share::decline_page(&p.store.root).unwrap();
    p.send(Agent::Claude, "UserPromptSubmit", json!({"prompt": "Refuse negative prices"}));
    fs::write(&path, "new\n").unwrap();
    let edit = json!({"tool_name": "Edit", "tool_response": {}, "tool_input": {"file_path": path, "old_string": "old", "new_string": "new"}});
    assert_eq!(p.send(Agent::Claude, "PostToolUse", edit), json!({}));
    let run = json!({"tool_name": "Bash", "tool_input": {"command": "echo a > a.md"}, "tool_response": {"stdout": "", "stderr": ""}});
    assert_eq!(p.send(Agent::Claude, "PostToolUse", run), json!({}));
    assert_eq!(p.send(Agent::Claude, "Stop", json!({"prompt_id": "t1"})), json!({}));
}

#[test]
fn two_hooks_for_one_event_answer_once() {
    let p = project();
    let prompt = json!({"hook_event_name": "UserPromptSubmit", "session_id": "s1", "prompt": "go on"});
    let first = |input: &Value| is_first(&p.store, Agent::Claude, input, 1).unwrap();
    assert!(first(&prompt));
    assert!(!first(&prompt));
    assert!(is_first(&p.store, Agent::Claude, &prompt, 2).unwrap(), "each command brings its own part");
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
    assert!(is_first(&p.store, Agent::Claude, input, 1).unwrap());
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

/// A chat of its own beside the others of the project, with Claude Code's record of it.
struct Chat<'a> {
    p: &'a Project,
    id: &'a str,
}

impl Chat<'_> {
    fn record(&self) -> PathBuf {
        self.p.dir.path().join(format!("{}.jsonl", self.id))
    }

    fn write(&self, lines: &[Value]) {
        let mut lines = lines.to_vec();
        lines.iter_mut().for_each(|line| line["cwd"] = self.p.store.root.to_str().unwrap().into());
        let text = lines.iter().map(|line| line.to_string() + "\n").collect::<String>();
        fs::write(self.record(), text).unwrap();
    }

    fn send(&self, event: &str, mut fields: Value) -> String {
        fields["session_id"] = self.id.into();
        fields["hook_event_name"] = event.into();
        fields["cwd"] = self.p.store.root.to_str().unwrap().into();
        fields["transcript_path"] = self.record().to_str().unwrap().into();
        let answer: Value = serde_json::from_str(&respond(&self.p.store, Agent::Claude, &fields).unwrap()).unwrap();
        answer["hookSpecificOutput"]["additionalContext"].as_str().unwrap_or_default().to_owned()
    }

    fn start(&self, source: &str) -> String {
        self.send("SessionStart", json!({"source": source}))
    }

    fn ask(&self, prompt: &str) -> String {
        self.send("UserPromptSubmit", json!({"prompt": prompt}))
    }

    fn said(&self) -> Vec<(String, Option<String>, String)> {
        let events = self.p.store.recent_events(Some(self.id), 50).unwrap();
        events.into_iter().rev().map(|event| (event.kind, event.tool, event.body)).collect()
    }
}

fn user(words: &str) -> Value {
    json!({"type": "user", "timestamp": "2026-01-31T10:20:30.456Z", "message": {"content": words}})
}

fn agent_says(words: &str) -> Value {
    json!({"type": "assistant", "timestamp": "2026-01-31T10:20:31.456Z", "message": {"content": [{"type": "text", "text": words}]}})
}

#[test]
fn a_new_chat_hears_the_last_one_without_a_call() {
    let p = project();
    let (old, new) = (Chat { p: &p, id: "old" }, Chat { p: &p, id: "new" });
    assert_eq!(old.start("startup"), begin::about(Agent::Claude), "the first chat of a project has nothing before it");
    assert!(old.ask("Prices are always whole cents, never floats").starts_with("Memorie: This is a new project"));
    old.send("Stop", json!({"last_assistant_message": "The price module uses cents. The invoice page is left."}));

    let text = new.start("startup");
    assert!(text.contains("Prices are always whole cents, never floats"), "{text}");
    assert!(text.contains("The invoice page is left."), "{text}");
    assert!(chars(&text) < ANSWER_CHARS);
    let first = new.ask("Go on");
    assert!(!first.contains("whole cents"), "never twice: {first}");
    // Chats that have their history, and those that help one, hear nothing.
    assert_eq!(Chat { p: &p, id: "back" }.start("resume"), "");
    assert_eq!(Chat { p: &p, id: "back" }.ask("Go on"), "");
    assert!(!new.send("SessionStart", json!({"source": "startup", "agent_id": "a1"})).contains("whole cents"));
    assert!(Chat { p: &p, id: "clear" }.start("clear").contains("whole cents"));
}

#[test]
fn a_chat_closed_in_the_middle_is_carried_on() {
    let p = project();
    let (cut, new) = (Chat { p: &p, id: "cut-1" }, Chat { p: &p, id: "new" });
    cut.start("startup");
    cut.ask("Move the shop to euros");
    let queued = json!({"type": "attachment", "timestamp": "2026-01-31T10:21:30Z",
        "attachment": {"type": "queued_command", "commandMode": "prompt", "origin": {"kind": "human"}, "prompt": "Keep the old rates"}});
    cut.write(&[user("Move the shop to euros"), agent_says("The table is done; now the pages"), queued.clone()]);

    let text = new.start("startup");
    assert!(text.contains("Keep the old rates") && text.contains("The table is done; now the pages"), "{text}");
    let unfinished = ("reply".to_owned(), Some("Unfinished".to_owned()), "The table is done; now the pages".to_owned());
    assert_eq!(cut.said().last(), Some(&unfinished));
    Chat { p: &p, id: "again" }.start("startup");
    assert_eq!(cut.said().len(), 3, "looking twice keeps it once");

    // It was only at work in another window, and ends its turn.
    cut.write(&[user("Move the shop to euros"), agent_says("The table is done; now the pages"), queued, agent_says("All in euros")]);
    cut.send("Stop", json!({"last_assistant_message": "All in euros"}));
    let said: Vec<String> = cut.said().into_iter().map(|(_, _, body)| body).collect();
    assert_eq!(said, ["Move the shop to euros", "Keep the old rates", "All in euros"]);
}

#[test]
fn what_another_chat_says_after_the_start_comes_with_the_first_prompt() {
    let p = project();
    let (open, other) = (Chat { p: &p, id: "open" }, Chat { p: &p, id: "other" });
    assert_eq!(open.start("startup"), begin::about(Agent::Claude));
    other.start("startup");
    other.ask("The logo is green from now on");
    other.send("Stop", json!({"last_assistant_message": "Green it is"}));
    let first = open.ask("Make the page");
    assert!(first.contains("The logo is green from now on"), "{first}");
    assert!(!open.ask("And the footer").contains("THE PERSON SAID"));
}

#[test]
fn a_chat_that_was_left_alone_hears_what_happened_meanwhile() {
    let p = project();
    let (old, other) = (Chat { p: &p, id: "old" }, Chat { p: &p, id: "other" });
    old.start("startup");
    old.ask("Paint the door");
    old.send("Stop", json!({"last_assistant_message": "Painted"}));
    assert_eq!(old.start("resume"), "", "nothing happened meanwhile");
    other.start("startup");
    other.ask("The door is red from now on");
    assert_eq!(old.start("resume"), "", "the other chat has finished nothing yet");
    other.send("Stop", json!({"last_assistant_message": "The door is red"}));
    assert_eq!(old.ask("And the wall"), "", "both are at work side by side");

    let later = |words: &str| {
        other.ask(words);
        other.send("Stop", json!({"last_assistant_message": "Done"}));
        p.store.conn.execute("UPDATE events SET ts = ts - 3600000 WHERE session = 'old'", []).unwrap();
    };
    later("Windows stay white");
    let told = old.ask("Go on");
    assert!(told.contains("Windows stay white") && !told.contains("Paint the door"), "{told}");
    assert_eq!(old.ask("Go on"), "", "once");
    later("The roof is new");
    assert!(old.start("resume").contains("The roof is new"));
    assert_eq!(old.start("resume"), "", "once");
}

#[test]
fn answers_and_tasks_of_a_turn_are_kept_with_it() {
    let p = project();
    let chat = Chat { p: &p, id: "s1" };
    chat.start("startup");
    chat.ask("Make the page");
    let call = |id: &str, tool: &str, input: Value| {
        json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": id, "name": tool, "input": input}]}})
    };
    let lines = [
        user("Make the page"),
        call("q", "AskUserQuestion", json!({})),
        json!({"type": "user", "toolUseResult": {"answers": {"Which colour?": "Green, key sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789"}},
            "message": {"content": [{"type": "tool_result", "tool_use_id": "q", "content": "ok"}]}}),
        call("t", "TodoWrite", json!({"todos": [{"content": "Footer", "status": "pending"}]})),
    ];
    chat.write(&lines);
    for _ in 0..2 {
        chat.send("Stop", json!({"last_assistant_message": ""}));
    }
    let said = chat.said();
    assert_eq!(said.len(), 3, "{said:?}");
    assert!(said[1].2.starts_with("Question: Which colour?\nAnswer: Green") && !said[1].2.contains("abcdefghij"), "{said:?}");
    assert_eq!(said[1].1.as_deref(), Some("AskUserQuestion"));
    assert_eq!(said[2], ("tool".into(), Some("Todos".into()), "[ ] Footer".into()));
}

#[test]
fn the_files_of_the_first_request_come_from_the_other_commands_once() {
    let p = project();
    fs::create_dir_all(p.store.root.join("src")).unwrap();
    let body = "def invoice_total(rows):\n    return sum(rows)\n\n".repeat(150);
    for name in ["invoice", "billing"] {
        fs::write(p.store.root.join(format!("src/{name}.py")), format!("import billing\n{body}")).unwrap();
    }
    index::sync(&p.store, Duration::from_secs(20)).unwrap();
    Chat { p: &p, id: "old" }.ask("Invoices are in cents");
    let chat = Chat { p: &p, id: "new" };
    chat.start("startup");
    let part = |part: usize, prompt: &str| {
        let input = json!({"hook_event_name": "UserPromptSubmit", "session_id": "new", "cwd": p.store.root, "prompt": prompt});
        let answer: Value = serde_json::from_str(&more(&p.store, Agent::Claude, &input, part).unwrap()).unwrap();
        answer["hookSpecificOutput"]["additionalContext"].as_str().unwrap_or_default().to_owned()
    };
    let prompt = "Round the total in src/invoice.py";
    let before: Vec<String> = (2..=PARTS).map(|at| part(at, prompt)).collect();
    chat.ask(prompt);
    let after: Vec<String> = (2..=PARTS).map(|at| part(at, prompt)).collect();
    assert_eq!(before, after, "it does not matter which command is first");
    assert!(before[0].contains("def invoice_total"), "{before:?}");
    assert!(before.iter().all(|text| chars(text) < ANSWER_CHARS));
    chat.send("Stop", json!({"last_assistant_message": "Done"}));
    chat.ask("And now the footer");
    assert!((2..=PARTS).all(|at| part(at, "And now the footer").is_empty()), "only the first request");
}
