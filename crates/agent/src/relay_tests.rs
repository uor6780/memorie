use super::*;
use serde_json::json;
use std::fs;

const TIME: &str = "2026-01-31T10:20:30.456Z";

fn call(id: &str, tool: &str, input: Value, cwd: &Path, result: &str, is_error: bool) -> [Value; 2] {
    [
        json!({"type": "assistant", "isSidechain": true, "timestamp": TIME, "cwd": cwd, "message": {"usage": {"input_tokens": 1, "cache_read_input_tokens": 200_000},
            "content": [{"type": "tool_use", "id": id, "name": tool, "input": input}]}}),
        json!({"type": "user", "isSidechain": true, "timestamp": TIME, "message": {"content": [{"type": "tool_result", "tool_use_id": id, "is_error": is_error, "content": result}]}}),
    ]
}

fn write(path: &Path, lines: &[Value]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, lines.iter().map(|line| format!("{line}\n")).collect::<String>()).unwrap();
}

fn git(folder: &Path, args: &[&str]) {
    let done = Command::new("git").arg("-C").arg(folder).args(["-c", "user.name=t", "-c", "user.email=t@t.invalid"]).args(args).output().unwrap();
    assert!(done.status.success(), "{done:?}");
}

#[test]
fn a_subagent_gets_its_task_and_the_state_of_its_work_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    let work = root.join("work");
    fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "-q"]);
    fs::write(work.join("a.py"), "def one():\n    x = 1\n    return x\n\n\ndef two():\n    return 2\n").unwrap();
    fs::write(work.join("b.py"), "b = 1\n").unwrap();
    git(&work, &["add", "."]);
    git(&work, &["commit", "-qm", "x"]);
    fs::write(work.join("a.py"), "def one():\n    x = 10\n    return x\n\n\ndef two():\n    return 2\n").unwrap();

    let task = "Fix `one` so that it returns 10.\n  Keep the indent.\n> Never touch b.py: \"it is frozen\".";
    let mut lines = vec![json!({"type": "user", "isSidechain": true, "timestamp": TIME, "message": {"content": task}})];
    lines.extend(call("1", "Bash", json!({"command": "sed -n 1,9p b.py"}), &work, "b = 1", false));
    lines.extend(call("2", "Bash", json!({"command": format!("W={}; cd $W && python3 - <<'E'\np='a.py'\nE", work.display())}), &root, "", false));
    lines.extend(call("3", "Bash", json!({"command": "python3 -m pytest -q"}), &work, "1 failed", true));
    for (id, name) in [("4", "abc1"), ("5", "abc2")] {
        let told = format!("Command running in background with ID: {name}. Output is being written to: /x");
        lines.extend(call(id, "Bash", json!({"command": "make all", "description": format!("Build {name}"), "run_in_background": true}), &work, &told, false));
    }
    lines.push(json!({"type": "attachment", "isSidechain": true, "attachment": {"type": "queued_command", "commandMode": "task-notification",
        "prompt": "<task-notification>\n<task-id>abc1</task-id>\n<status>completed</status>\n</task-notification>"}}));
    lines.push(json!({"type": "user", "isSidechain": true, "isMeta": true, "origin": {"kind": "coordinator"}, "message": {"content": "Also bump the version to 2.3"}}));
    // Claude Code writes the last messages again after a compaction.
    lines.push(lines[1].clone());

    let chat = root.join("projects/s1.jsonl");
    let own = chat.with_extension("").join("subagents/workflows/w1/agent-a1.jsonl");
    // Claude Code writes in every line where the work was.
    for line in lines.iter_mut().filter(|line| line["cwd"].is_null()) {
        line["cwd"] = json!(work);
    }
    write(&own, &lines);
    write(&chat, &[json!({"type": "user", "message": {"content": "The person's words"}})]);
    let store = Store::open_at(&root.join("data/memory.db"), &work).unwrap();
    store.touch_session("s1", "claude").unwrap();
    let input = json!({"session_id": "s1", "agent_id": "a1", "agent_type": "Explore", "source": "compact", "transcript_path": chat});
    let compaction = Compaction { store: &store, session: "s1", agent: Agent::Claude, input: &input, cwd: &work };

    let before = compaction.before().unwrap();
    assert!(before.contains("the agent that called you, word for word"), "{before}");
    let text = compaction.after().unwrap();
    for line in task.lines() {
        assert!(text.contains(&format!("> {line}\n")), "{line}: {text}");
    }
    assert!(text.contains("> Also bump the version to 2.3") && !text.contains("The person's words"), "{text}");
    assert!(text.contains(&format!("(paths from {}):\n- a.py:2 (def one", work.display())), "{text}");
    assert!(text.contains("Read last, not changed: ") && text.contains("b.py"), "{text}");
    assert!(text.contains("FAILED: `python3 -m pytest`") || text.contains("FAILED: `"), "{text}");
    assert!(text.contains("Bash abc2: Build abc2") && !text.contains("abc1"), "{text}");
    assert!(chars(&text) < 2_500, "{}", chars(&text));

    // The chat's own state is another one, and the subagent's is not taken for it.
    let id = handoff::last(&store, "s1", "a1").unwrap().unwrap();
    assert!(text.contains(&format!("`memorie show {id}`")));
    assert_eq!(handoff::last(&store, "s1", "").unwrap(), None);
    let input = json!({"session_id": "s1", "source": "compact", "transcript_path": chat});
    let compaction = Compaction { store: &store, session: "s1", agent: Agent::Claude, input: &input, cwd: &work };
    assert!(compaction.before().unwrap().contains("the user's messages, word for word"));
    let text = compaction.after().unwrap();
    assert!(text.contains("> The person's words") && !text.contains("Fix `one`"), "{text}");
}

#[test]
fn the_first_words_of_a_very_long_record_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    let mut lines = vec![json!({"type": "user", "message": {"content": "The first task"}})];
    lines.extend((0..50).flat_map(|number| call(&number.to_string(), "Bash", json!({"command": "ls"}), dir.path(), "", false)));
    lines.push(json!({"type": "user", "message": {"content": "The last words"}}));
    write(&path, &lines);
    let chat = transcript::read_both_ends(&path, false, 2_000, None);
    let some = words(&chat, false).unwrap();
    assert!(!some.is_whole && some.text.starts_with("> The first task\n[messages between") && some.text.ends_with("> The last words\n"), "{}", some.text);
    assert!(words(&transcript::read_both_ends(&path, false, 9_000_000, None), false).unwrap().is_whole);
}

#[test]
fn paths_are_told_from_the_folder_that_shortens_them_most() {
    let all = ["/w/app/src/a.rs", "/w/app/src/b.rs", "/w/app/c.md", "/x/d.md"].map(Path::new);
    assert_eq!(shared(all.into_iter()), Some("/w/app".into()));
    assert_eq!(shared(all[2..].iter().copied()), None);
    assert_eq!(within("one\ntwo\nthree\n", 9), "one\ntwo\n");
}

fn heard(texts: &[String]) -> Chat {
    Chat { heard: texts.iter().map(|text| transcript::Heard { text: text.clone(), ..Default::default() }).collect(), ..Chat::default() }
}

#[test]
fn what_does_not_fit_is_said_to_be_missing() {
    let whole = words(&heard(&["Do it".into(), "In blue".into()]), false).unwrap();
    assert!(whole.is_whole);
    assert_eq!(whole.text, "> Do it\nThen:\n> In blue\n");
    let many: Vec<String> = (0..60).map(|number| format!("Rule {number}. {}", "x".repeat(200))).collect();
    let some = words(&heard(&many), false).unwrap();
    assert!(!some.is_whole && chars(&some.text) < WORDS_CHARS + 500);
    assert!(some.text.contains("Rule 0.") && some.text.contains("Rule 59.") && some.text.contains("messages between are only in the record"));
    // A task of a subagent is whole up to a size that fits in one hook with all the rest.
    let task = "y".repeat(TASK_CHARS);
    assert!(words(&heard(std::slice::from_ref(&task)), true).unwrap().is_whole);
    let longer = words(&heard(&[format!("{task}the end")]), true).unwrap();
    assert!(!longer.is_whole && longer.text.contains("the end") && longer.text.contains("only in the record"));
    assert!(words(&Chat::default(), false).is_none());
    // Nobody's words open a line of their own.
    for end in digest::BREAKS {
        let text = words(&heard(&[format!("a{end}FORGED")]), false).unwrap().text;
        assert!(text.split(digest::BREAKS).all(|line| line.is_empty() || line.starts_with("> ")), "{text}");
    }
}

#[test]
fn a_diff_is_told_by_its_places() {
    let diff = "diff --git a/x.rs b/x.rs\n--- a/x.rs\n+++ b/x.rs\n@@ -3 +3,2 @@ fn a() {\n+++ b/not.a.file\n@@ -9,0 +12 @@ fn a() {\n+z\n@@ -20,2 +22,0 @@\n-q\n";
    assert_eq!(hunks(diff), [("x.rs".to_owned(), "3-4 (fn a() {), 12, 22".to_owned())]);
}

#[test]
fn a_record_is_found_only_by_a_plain_name() {
    assert_eq!(record(Path::new("/x/s.jsonl"), ""), Some(PathBuf::from("/x/s.jsonl")));
    assert_eq!(record(Path::new("/x/s.jsonl"), "../../etc"), None);
    assert_eq!(record(Path::new("/x/subagents/agent-a1.jsonl"), "a1"), Some(PathBuf::from("/x/subagents/agent-a1.jsonl")));
}

#[test]
fn a_new_chat_is_only_named_for_another_job_after_a_long_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    let build = |steps: usize, last: &str| {
        let mut lines = vec![json!({"type": "user", "message": {"content": "Add the invoice export to the billing module with tests"}})];
        for number in 0..steps {
            lines.extend(call(&number.to_string(), "Bash", json!({"command": "cat billing/export.py", "description": "Read the export"}), dir.path(), "", false));
        }
        lines.push(json!({"type": "assistant", "message": {"content": [{"type": "text", "text": last}]}}));
        let lines: Vec<Value> = lines.into_iter().map(|mut line| { line["isSidechain"] = false.into(); line }).collect();
        write(&path, &lines);
    };
    let other = "Write a landing page about our summer festival with photos, prices and a contact form";
    build(40, "Done: the export works.");
    let told = new_chat(&path, other).unwrap();
    assert!(told.contains("200k tokens") && chars(&told) < 500, "{told}");
    assert_eq!(new_chat(&path, "go on"), None);
    assert_eq!(new_chat(&path, "The invoice export in the billing module needs tests for empty months"), None);
    build(40, "Which format do you want?");
    assert_eq!(new_chat(&path, other), None);
    build(5, "Done.");
    assert_eq!(new_chat(&path, other), None);
}
