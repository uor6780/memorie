use super::*;
use serde_json::json;
use std::fs;

fn project() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap().join("work");
    fs::create_dir(&root).unwrap();
    let store = Store::open_at(&dir.path().join("data/memory.db"), &root).unwrap();
    (dir, store)
}

#[test]
fn lines_are_replaced_by_name_and_nothing_else_is_lost() {
    let (_dir, store) = project();
    let add = |lines: &str| save(&store, "s1", "claude", lines).unwrap();
    add("Goal: move to a queue\n- Retries: 7, pier-9 is slow\nSee https://a.example/x");
    let note = add("retries: 5, was 7, the audit allows 8 minutes\nSee https://b.example/x");
    assert_eq!(
        note,
        "Goal: move to a queue\nretries: 5, was 7, the audit allows 8 minutes\nSee https://a.example/x\nSee https://b.example/x"
    );
    // One name for several items must not make them eat each other.
    add("Rule: first line is `# a: b`\nRule: money is integer");
    let note = add("Rule: no floats");
    assert_eq!(note.matches("Rule: ").count(), 3, "{note}");
    assert_eq!(add("Rule: no floats"), note);
    assert!(!add("Rule:").contains("Rule"));
    let kept: i64 = store.conn.query_row("SELECT COUNT(*) FROM events", [], |row| row.get(0)).unwrap();
    assert_eq!(kept, 1);
}

#[test]
fn a_note_has_a_chat_a_limit_and_no_secrets() {
    let (_dir, store) = project();
    assert!(save(&store, "", "claude", "Goal: x").is_err());
    let note = save(&store, "s1", "claude", "Key: password=hunter2hunter2 for the test").unwrap();
    assert!(!note.contains("hunter2"), "{note}");
    assert!(save(&store, "s1", "claude", &"word ".repeat(600)).is_err());
    assert_eq!(find(&store, "s1").unwrap().unwrap().1, note);
}

#[test]
fn without_a_note_a_compaction_is_as_it_was() {
    let (_dir, store) = project();
    let input = json!({"session_id": "s1", "trigger": "auto", "custom_instructions": null});
    assert_eq!(before_compaction(&store, &input).unwrap(), "");
    assert_eq!(after_compaction(&store, &input).unwrap(), SEARCH);
    assert_eq!(after_clear(&store, &input).unwrap(), None);
    save(&store, "s1", "claude", "Goal: x").unwrap();
    save(&store, "s1", "claude", "Goal:").unwrap();
    assert_eq!(before_compaction(&store, &input).unwrap(), "");
    save(&store, "s1", "claude", "Goal: y").unwrap();
    let kept: i64 = store.conn.query_row("SELECT COUNT(*) FROM events", [], |row| row.get(0)).unwrap();
    assert_eq!(kept, 1);
}

#[test]
fn a_note_goes_through_a_compaction_whole() {
    let (_dir, store) = project();
    let input = json!({"session_id": "s1", "source": "compact"});
    after_note(&store, "claude", &json!({"session_id": "s1", "tool_input": {"kind": "session", "text": "Rule 1: first line is `# <a>`"}})).unwrap();
    after_note(&store, "claude", &json!({"session_id": "s1", "tool_input": {"kind": "decision", "text": "Other: no"}})).unwrap();
    let before = before_compaction(&store, &input).unwrap();
    assert!(before.contains("350 words") && before.contains("Rule 1: first line is `# <a>`"), "{before}");
    assert!(!before.starts_with('{'), "the hook drops text that looks like JSON");
    let after = after_compaction(&store, &input).unwrap();
    assert!(after.contains("Rule 1: first line is `# <a>`") && after.ends_with(SEARCH) && !after.contains("Other"), "{after}");
    let agent = json!({"session_id": "s1", "agent_id": "a1"});
    assert_eq!(before_compaction(&store, &agent).unwrap(), "");
}

#[test]
fn a_clean_chat_is_offered_the_last_recent_note() {
    let (_dir, store) = project();
    save(&store, "s1", "claude", "Goal: x").unwrap();
    let input = json!({"session_id": "s2", "source": "clear"});
    let line = after_clear(&store, &input).unwrap().unwrap();
    assert!(line.contains("event:1") && !line.contains('\n'), "{line}");
    assert_eq!(after_clear(&store, &json!({"session_id": "s1"})).unwrap(), None);
    store.conn.execute("UPDATE events SET ts = ts - ?1", [RECENT_MS + 1]).unwrap();
    assert_eq!(after_clear(&store, &input).unwrap(), None);
}

#[test]
fn the_texts_stay_short() {
    // About 3.6 characters are one token of English.
    for (text, most) in [(SEARCH, 70), (SUMMARY, 470)] {
        assert!(text.chars().count() <= most, "{}: {text}", text.chars().count());
    }
}

#[test]
fn after_a_clear_the_connector_leaves_the_old_note_alone() {
    let (_dir, store) = project();
    store.touch_session("s1", "claude").unwrap();
    save_from_connector(&store, "s1", "claude", "Rule: old").unwrap();
    store.conn.execute("UPDATE sessions SET started = started - 9000, last_seen = last_seen - 9000", []).unwrap();
    store.touch_session("s2", "claude").unwrap();
    let lines = json!({"session_id": "s2", "tool_input": {"kind": "session", "text": "Rule: new"}});
    save_from_connector(&store, "s1", "claude", "Rule: new").unwrap();
    after_note(&store, "claude", &lines).unwrap();
    after_note(&store, "claude", &lines).unwrap();
    assert_eq!(find(&store, "s1").unwrap().unwrap().1, "Rule: old");
    assert_eq!(find(&store, "s2").unwrap().unwrap().1, "Rule: new");
}
