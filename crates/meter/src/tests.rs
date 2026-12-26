use std::io::Cursor;
use std::path::Path;

use serde_json::{Value, json};

use super::*;
use crate::read::{Call, Session};
use crate::sim::{Assumed, Lever, replay};
use crate::totals::reported;

const ASSUMED: Assumed = Assumed {
    summary: 5_000.0,
    handoff: 5_000.0,
    chars_per_token: 4.0,
    built_in: 20_000.0,
    rework_added: 2_000.0,
    rework_output: 300.0,
};

fn said(id: &str, usage: [u64; 4], content: Value) -> String {
    let [input, write, read, output] = usage;
    json!({"type": "assistant", "message": {"id": id, "content": content, "usage": {
        "input_tokens": input, "cache_creation_input_tokens": write,
        "cache_read_input_tokens": read, "output_tokens": output}}})
    .to_string()
}

fn tool(id: &str, name: &str, input: Value) -> Value {
    json!([{"type": "tool_use", "id": id, "name": name, "input": input}])
}

fn result(id: &str, text: &str) -> String {
    json!({"type": "user", "message": {"role": "user", "content": [
        {"type": "tool_result", "tool_use_id": id, "content": [{"type": "text", "text": text}]}]}})
    .to_string()
}

fn call(id: &str, write: f64, read: f64) -> Call {
    Call { id: id.into(), cache_write: write, cache_read: read, output: 100.0, ..Call::default() }
}

fn one(calls: Vec<Call>) -> Vec<Session> {
    vec![Session { calls, ..Session::default() }]
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 0.01, "{a} is not {b}");
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| a.to_string()).collect()
}

#[test]
fn reads_one_entry_per_message_and_survives_bad_lines() {
    let lines = [
        json!({"type": "user", "message": {"content": "hello you"}}).to_string(),
        said("m1", [1, 10, 0, 1], json!([{"type": "text", "text": "look"}])),
        "{broken".to_string(),
        said("m1", [2, 100, 0, 50], tool("t1", "Read", json!({}))),
        result("t1", "12345678"),
        // The same message goes on after its first result.
        said("m1", [2, 100, 0, 60], tool("t2", "Bash", json!({"command": "rm x"}))),
        result("t2", "gone"),
        "{\"type\": \"assistant\", \"message\": null}".to_string(),
        "[1, 2]".to_string(),
        // A local error message, never sent to the model.
        said("local", [0, 0, 0, 0], json!([{"type": "text", "text": "limit"}])),
        said("m2", [1, 20, 100, 7], json!([])),
    ];
    let (session, bad) = read::session(Cursor::new(lines.join("\n")));
    assert_eq!(bad, 1);
    assert_eq!(session.calls.len(), 2);
    let first = &session.calls[0];
    assert_eq!((first.input, first.cache_write, first.output), (2.0, 100.0, 60.0));
    assert_eq!((first.user_chars, first.text_chars, first.tools.len()), (9, 4, 2));
    assert!(!first.read_only);
    let second = &session.calls[1];
    assert_eq!(second.results, [("Read".to_string(), 8), ("Bash".to_string(), 4)]);
}

#[test]
fn an_unchanged_replay_gives_the_real_usage() {
    let mut calls = vec![
        call("a", 30_000.0, 12_000.0),
        call("b", 8_000.0, 42_000.0),
        call("miss", 55_000.0, 0.0),
        call("part", 30_000.0, 40_000.0),
        call("shrinks", 0.0, 65_000.0),
        call("restart", 20_000.0, 10_000.0),
        call("restart that grows", 40_000.0, 0.0),
        call("last", 2_500.0, 40_000.0),
    ];
    calls[1].input = 77.0;
    calls[3].results = vec![("Bash".into(), 9_000)];
    calls[5].compacted = true;
    calls[6].compacted = true;
    let sessions = one(calls);
    let (real, same) = (reported(&sessions), replay(&sessions, &Lever::default(), &ASSUMED));
    close(same.input, real.input);
    close(same.cache_write, real.cache_write);
    close(same.cache_read, real.cache_read);
    close(same.output, real.output);
    close(same.calls, real.calls);
}

#[test]
fn a_ceiling_pays_for_its_compaction() {
    let sessions = one(vec![
        call("a", 40_000.0, 0.0),
        call("b", 80_000.0, 40_000.0),
        call("c", 1_000.0, 120_000.0),
        call("d", 1_000.0, 121_000.0),
    ]);
    let lever = Lever { ceiling: Some(100_000.0), ..Lever::default() };
    let new = replay(&sessions, &lever, &ASSUMED);
    // Call b has nothing to compact yet; c does: 40k prefix + 10k + its own 1k.
    assert_eq!(new.compactions, 1);
    close(new.calls, 5.0);
    close(new.cache_read, 40_000.0 + 120_000.0 + 51_000.0);
    close(new.cache_write, 40_000.0 + 80_000.0 + 51_000.0 + 1_000.0);
    close(new.output, 400.0 + 5_000.0);

    let lever = Lever { built_in: true, ..lever };
    close(replay(&sessions, &lever, &ASSUMED).cache_write, 120_000.0 + 61_000.0 + 1_000.0);

    let lever = Lever { built_in: false, rework_calls: 2.0, ..lever };
    let again = replay(&sessions, &lever, &ASSUMED);
    close(again.calls, 7.0);
    close(again.cache_write, new.cache_write + 4_000.0);
}

#[test]
fn merged_reads_drop_a_call_and_keep_its_tokens() {
    let mut calls = vec![
        call("a", 10_000.0, 0.0),
        call("b", 1_000.0, 10_000.0),
        call("c", 1_000.0, 11_000.0),
    ];
    calls[0].read_only = true;
    calls[1].read_only = true;
    let new = replay(&one(calls), &Lever { merge: 2, ..Lever::default() }, &ASSUMED);
    close(new.calls, 2.0);
    close(new.output, 300.0);
    close(new.cache_read, 10_000.0);
    close(new.cache_write, 12_000.0);
}

#[test]
fn shorter_results_and_prefix_shrink_every_later_call() {
    let mut calls = vec![
        call("a", 10_000.0, 0.0),
        call("b", 2_000.0, 10_000.0),
        call("c", 0.0, 12_000.0),
    ];
    calls[1].results = vec![("Bash".into(), 4_000)];
    let sessions = one(calls);
    let half = Lever { keep: vec![("Bash", 0.5)], ..Lever::default() };
    let new = replay(&sessions, &half, &ASSUMED);
    close(new.cache_write, 11_500.0);
    close(new.cache_read, 21_500.0);
    let small = Lever { prefix: 0.5, ..Lever::default() };
    let new = replay(&sessions, &small, &ASSUMED);
    close(new.cache_write, 7_000.0);
    close(new.cache_read, 12_000.0);
}

#[test]
fn sources_add_up_to_the_whole_context() {
    let mut calls = vec![
        call("a", 10_000.0, 0.0),
        call("b", 3_000.0, 10_000.0),
        call("c", 0.0, 12_000.0),
        call("d", 5_000.0, 0.0),
    ];
    calls[0].tools = vec![("Bash".into(), 400)];
    calls[1].results = vec![("Bash".into(), 4_000)];
    let sessions = one(calls);
    let sources = report::carried(&sessions, 4.0);
    let real = reported(&sessions);
    close(sources.iter().map(|(_, t)| t).sum(), real.cache_read + real.cache_write);
    let bash = sources.iter().find(|(name, _)| name == "Bash results").unwrap().1;
    close(bash, 1_000.0 + 1_000.0 * 2.0 / 3.0);
}

fn home() -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    let mine = home.path().join("projects").join(read::folder_name(Path::new("/made/up.app")));
    let nested = mine.join("s1").join("subagents");
    std::fs::create_dir_all(&nested).unwrap();
    let first = [
        said("m1", [0, 9_000, 0, 50], tool("t1", "Read", json!({"file_path": "PRIVATE"}))),
        result("t1", &"PRIVATE ".repeat(100)),
        said("m2", [3, 1_000, 9_000, 50], json!([{"type": "text", "text": "PRIVATE"}])),
    ];
    std::fs::write(mine.join("s1.jsonl"), first.join("\n")).unwrap();
    // A resumed session repeats an earlier call, and it is paid only once.
    let second = [first[0].clone(), said("m3", [0, 500, 9_000, 10], json!([]))];
    std::fs::write(nested.join("agent.jsonl"), second.join("\n")).unwrap();
    home
}

#[test]
fn the_report_is_short_and_has_no_conversation_text() {
    let home = home();
    let text = run(home.path(), None, &[]).unwrap();
    assert!(text.lines().count() <= 25, "{text}");
    assert!(text.contains("2 sessions") && text.contains("3 model calls"), "{text}");
    assert!(!text.contains("PRIVATE"));

    let json = run(home.path(), None, &strings(&["--json", "--project", "/made/up.app"])).unwrap();
    let json: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(json["total"]["cache_write"], 10_500.0);
    assert_eq!(json["total"]["cache_read"], 18_000.0);

    let none = run(home.path(), None, &strings(&["--project", "/made"])).unwrap();
    assert!(none.starts_with("No sessions"), "{none}");
}

#[test]
fn the_simulation_states_its_limits() {
    let home = home();
    let text = run(home.path(), None, &strings(&["--simulate"])).unwrap();
    assert!(text.contains("nothing about the quality") && text.contains("Assumptions:"), "{text}");
    assert!(text.contains("the replay is 0.00% off"), "{text}");
    let json = run(home.path(), None, &strings(&["--simulate", "--json"])).unwrap();
    let json: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(json["levers"].as_array().unwrap().len(), report::levers().len());
}

#[test]
fn wrong_options_are_explained() {
    let nowhere = Path::new("/nowhere");
    for args in [&["--days"][..], &["--days", "x"], &["--days", "0"], &["--what"]] {
        assert!(run(nowhere, None, &strings(args)).is_err(), "{args:?}");
    }
    assert!(run(nowhere, None, &strings(&["--help"])).unwrap().contains("--simulate"));
    assert!(run(nowhere, None, &[]).unwrap().starts_with("No sessions"));
}

#[test]
fn only_plain_looking_counts_as_reading() {
    let line = |command: &str| {
        let used = tool("t", "Bash", json!({ "command": command }));
        read::session(Cursor::new(said("m", [1, 1, 1, 1], used))).0.calls[0].read_only
    };
    assert!(line("cd a && git diff | head -5 2>/dev/null"));
    assert!(line("sed -n 1,5p a; ls"));
    for writes in ["sed -i s/a/b/ f", "cat a > b", "cargo test", "find . -delete", "echo $(rm a)"] {
        assert!(!line(writes), "{writes}");
    }
}

#[test]
fn subagents_have_their_own_prefix_and_savings() {
    let mut sessions = one(vec![call("a", 40_000.0, 0.0), call("b", 1_000.0, 40_000.0)]);
    let lever = Lever { agent_prefix: Some(10_000.0), ..Lever::default() };
    close(replay(&sessions, &lever, &ASSUMED).cache_write, 41_000.0);
    sessions[0].subagent = true;
    let new = replay(&sessions, &lever, &ASSUMED);
    close(new.cache_write, 11_000.0);
    close(new.cache_read, 10_000.0);
    let [main, agents] = totals::kinds(&sessions);
    assert_eq!((main.sessions, agents.sessions), (0, 1));
    close(agents.total.calls, 2.0);
}

#[test]
fn a_miss_is_filed_under_its_pause() {
    let mut calls = vec![
        call("a", 10_000.0, 0.0),
        call("b", 1_000.0, 10_000.0),
        call("c", 12_000.0, 0.0),
    ];
    for (call, at) in calls.iter_mut().zip([1_000.0, 1_010.0, 2_000.0]) {
        (call.began, call.ended) = (at, at);
    }
    let pauses = totals::pauses(&one(calls));
    assert_eq!((pauses[0].calls, pauses[0].misses), (1, 0));
    assert_eq!((pauses[1].calls, pauses[1].misses), (1, 1));
    close(pauses[1].extra_cost, 11_000.0 * 1.15);
}

#[test]
fn times_become_seconds() {
    assert_eq!(read::seconds("1970-01-01T00:00:01.500Z"), Some(1.0));
    assert_eq!(read::seconds("2024-02-29T12:00:00Z"), Some(1_709_208_000.0));
    assert_eq!(read::seconds("soon"), None);
}

/// A message with a time and all its cache written for an hour.
fn dated(id: &str, time: &str, write: u64, read: u64) -> String {
    let mut line: Value = serde_json::from_str(&said(id, [0, write, read, 10], json!([]))).unwrap();
    line["timestamp"] = json!(time);
    line["message"]["usage"]["cache_creation"] = json!({"ephemeral_1h_input_tokens": write});
    line.to_string()
}

#[test]
fn old_calls_of_a_recent_file_are_not_counted() {
    let home = tempfile::tempdir().unwrap();
    let mine = home.path().join("projects").join("p");
    std::fs::create_dir_all(&mine).unwrap();
    let lines =
        [dated("old", "2020-01-01T00:00:00Z", 5_000, 0), dated("new", "2999-01-01T00:00:00Z", 100, 5_000)];
    std::fs::write(mine.join("s.jsonl"), lines.join("\n")).unwrap();
    let json = run(home.path(), None, &strings(&["--json"])).unwrap();
    let json: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(json["total"]["calls"], 1.0);
    assert_eq!(json["total"]["cache_write_1h"], 100.0);
    // Written for an hour x2, read x0.1 or whole, 10 of output x5.
    assert_eq!(json["weighted_cost"], 200.0 + 500.0 + 50.0);
    assert_eq!(json["weighted_cost_reads_whole"], 200.0 + 5_000.0 + 50.0);
    // The replay still knows the context the old call left.
    let text = run(home.path(), None, &strings(&["--simulate"])).unwrap();
    assert!(text.contains("the replay is 0.00% off"), "{text}");

    // A file with only old calls has no session to show.
    std::fs::write(mine.join("s.jsonl"), &lines[0]).unwrap();
    assert!(run(home.path(), None, &[]).unwrap().starts_with("No sessions"));
}

#[test]
fn fewer_calls_of_subagents_keep_what_was_returned() {
    let calls = (0..11).map(|n| {
        let write = if n == 0 { 10_000.0 } else { 1_000.0 };
        call(&n.to_string(), write, f64::from(n.min(1)) * 9_000.0 + f64::from(n) * 1_000.0)
    });
    let mut sessions = one(calls.collect());
    let lever = Lever { agent_batch: 0.2, ..Lever::default() };
    let same = reported(&sessions);
    close(replay(&sessions, &lever, &ASSUMED).calls, 11.0);
    sessions[0].subagent = true;
    let new = replay(&sessions, &lever, &ASSUMED);
    close(new.calls, 9.0);
    close(new.output, same.output);
    close(new.cache_write, same.cache_write);
    assert!(new.cache_read < same.cache_read);
    let quiet = Lever { agent_output: 0.8, ..Lever::default() };
    close(replay(&sessions, &quiet, &ASSUMED).output, same.output * 0.8);
}

#[test]
fn main_levers_leave_subagents_alone() {
    let mut sessions = one(vec![call("a", 90_000.0, 0.0), call("b", 80_000.0, 90_000.0)]);
    let lever = Lever {
        main_prefix: Some(40_000.0),
        main_ceiling: Some(100_000.0),
        ..Lever::default()
    };
    close(replay(&sessions, &lever, &ASSUMED).cache_write, 120_000.0);
    sessions[0].subagent = true;
    close(replay(&sessions, &lever, &ASSUMED).cache_write, 170_000.0);
}

/// A subagent that starts at `start` and makes a second call.
fn agent(home: &Path, name: &str, kind: &str, start: u64) {
    let dir = home.join("projects").join("p").join("s").join("subagents");
    std::fs::create_dir_all(&dir).unwrap();
    // Memorie's light agent has the name of the built-in one.
    let (kind, own, told) = match kind {
        "light" => ("general-purpose", true, read::LIGHT_MARK),
        "whole" => ("general-purpose", true, read::WHOLE_MARK),
        kind => (kind, false, "PRIVATE"),
    };
    let lines = [
        json!({"type": "attachment", "attachment": {"type": "prompt_snapshot",
            "systemPrompt": ["General.", format!("{told} Do all of it.")]}})
        .to_string(),
        said(&format!("{name}-1"), [0, start, 0, 0], json!([])),
        said(&format!("{name}-2"), [0, 0, start, 0], json!([])),
    ];
    std::fs::write(dir.join(format!("{name}.jsonl")), lines.join("\n")).unwrap();
    // The session that launches them; ordinary ones start at half of it.
    let session = home.join("projects/p/s.jsonl");
    if !session.exists() {
        std::fs::write(session, said("main", [0, 100_000, 0, 0], json!([]))).unwrap();
    }
    let about = json!({"agentType": kind, "isBuiltIn": !own, "toolUseId": format!("by-{name}"), "description": "PRIVATE"}).to_string();
    std::fs::write(dir.join(format!("{name}.meta.json")), about).unwrap();
}

#[test]
fn the_median_of_an_even_list_is_between_the_middle_ones() {
    for (list, middle) in [(&[][..], 0.0), (&[4.0], 4.0), (&[3.0, 1.0], 2.0), (&[9.0, 1.0, 2.0], 2.0), (&[4.0, 1.0, 100.0, 2.0], 3.0)] {
        assert_eq!(crate::totals::median(&mut list.to_vec()), middle, "{list:?}");
    }
}

#[test]
fn savings_come_only_from_real_starts() {
    let home = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let look = || savings::measure(home.path(), Some(data.path())).of(None);
    assert_eq!(look(), Savings::default());
    assert!(savings::text(&look()).unwrap().contains("nothing to count"));

    for n in 0..MIN_RUNS - 1 {
        agent(home.path(), &format!("o{n}"), "general-purpose", 50_000);
    }
    agent(home.path(), "light", "light", 10_000);
    // These start small for reasons of their own.
    agent(home.path(), "fork", "fork", 1_000);
    agent(home.path(), "mine", "my-agent", 1_000);
    let few = look();
    assert_eq!((few.light.runs, few.ordinary.runs, few.net_tokens), (1, MIN_RUNS - 1, None));
    assert!(savings::text(&few).unwrap().contains("Not enough data"));

    agent(home.path(), "last", "Explore", 50_000);
    // A copy of a run in another file is the same run.
    let dir = home.path().join("projects/p/s/subagents");
    std::fs::copy(dir.join("light.jsonl"), dir.join("copy.jsonl")).unwrap();
    std::fs::copy(dir.join("light.meta.json"), dir.join("copy.meta.json")).unwrap();
    let found = look();
    assert_eq!((found.light.runs, found.light.calls), (1, 2));
    close(found.net_tokens.unwrap(), 80_000.0);
    // Written once and read once.
    close(found.net_weighted.unwrap(), 40_000.0 * 1.35);
    close(found.net_weighted_reads_whole.unwrap(), 40_000.0 * 2.25);
    assert!(!found.comparable);
    let text = savings::text(&found).unwrap();
    assert!(text.contains("not enough data. Each side needs"), "{text}");

    // A light agent that starts larger is counted against.
    agent(home.path(), "worse", "plugin:memorie-explorer", 100_000);
    close(look().net_tokens.unwrap(), 80_000.0 - 100_000.0);
    assert!(savings::text(&look()).unwrap().contains("No saving yet: Memorie has added 20k more than it saved."));

    for n in 0..MIN_RUNS {
        agent(home.path(), &format!("l{n}"), "light", 10_000);
    }
    let found = look();
    assert!(found.comparable);
    let text = savings::text(&found).unwrap();
    assert!(text.contains("per run, median: ordinary 68k | 112k, light 14k | 22k (-80% | -80%)"), "{text}");
}

#[test]
fn a_light_agent_in_a_small_setup_does_not_claim_the_usual_start() {
    let home = tempfile::tempdir().unwrap();
    for n in 0..MIN_RUNS {
        agent(home.path(), &format!("o{n}"), "Plan", 50_000);
    }
    let small = home.path().join("small");
    agent(&small, "light", "light", 10_000);
    std::fs::write(
        small.join("projects/p/s.jsonl"),
        ["{broken", "[]", &said("main", [0, 40_000, 0, 0], json!([]))].join("\n"),
    )
    .unwrap();
    std::fs::rename(small.join("projects/p"), home.path().join("projects/q")).unwrap();
    let found = savings::measure(home.path(), None).of(None);
    assert_eq!(found.ordinary.start, 50_000.0);
    assert_eq!(found.replaced_start, Some(20_000.0));
    close(found.net_tokens.unwrap(), 20_000.0);
    // Without its session nothing is claimed.
    std::fs::remove_file(home.path().join("projects/q/s.jsonl")).unwrap();
    close(savings::measure(home.path(), None).of(None).net_tokens.unwrap(), 0.0);
}

/// Twenty ordinary runs and a light one: 80k saved.
fn twenty_and_one() -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    for n in 0..MIN_RUNS {
        agent(home.path(), &format!("o{n}"), "general-purpose", 50_000);
    }
    agent(home.path(), "light", "light", 10_000);
    home
}

fn add_line(file: &Path, line: &str) {
    let old = std::fs::read_to_string(file).unwrap();
    std::fs::write(file, format!("{old}\n{line}")).unwrap();
}

#[test]
fn the_agents_in_this_repository_are_recognised() {
    let light = include_str!("../../../agents/memorie-light.md");
    assert!(light.contains(read::LIGHT_MARK) && light.contains(read::HANDED_BACK));
    let whole = include_str!("../../../agents/general-purpose.md");
    assert!(whole.contains(read::WHOLE_MARK) && !whole.contains(read::LIGHT_MARK) && !whole.contains(read::HANDED_BACK));
}

#[test]
fn the_agent_with_every_tool_saves_nothing_and_tells_the_usual_start() {
    let home = tempfile::tempdir().unwrap();
    for n in 0..MIN_RUNS {
        agent(home.path(), &format!("w{n}"), "whole", 50_000);
    }
    let look = || savings::measure(home.path(), None).of(None);
    assert_eq!((look().light.runs, look().ordinary.runs, look().net_tokens), (0, MIN_RUNS, None));
    let text = savings::text(&look()).unwrap();
    assert!(text.contains("no light agent was used yet") && text.contains("cannot be proven"), "{text}");
    agent(home.path(), "light", "memorie-light", 10_000);
    close(look().net_tokens.unwrap(), 80_000.0);
    // One that started larger is said to.
    agent(home.path(), "worse", "memorie-light", 200_000);
    let text = savings::text(&look()).unwrap();
    assert!(text.contains("-220k because light agents started larger"), "{text}");
}

#[test]
fn an_agent_of_the_user_with_a_built_in_name_is_neither() {
    let home = twenty_and_one();
    let dir = home.path().join("projects/p/s/subagents");
    agent(home.path(), "theirs", "general-purpose", 1_000);
    let about = json!({"agentType": "general-purpose", "isBuiltIn": false}).to_string();
    std::fs::write(dir.join("theirs.meta.json"), about).unwrap();
    let found = savings::measure(home.path(), None).of(None);
    assert_eq!((found.light.runs, found.ordinary.runs), (1, MIN_RUNS));
}

#[test]
fn full_agents_started_by_a_light_one_count_against() {
    let home = twenty_and_one();
    let look = || savings::measure(home.path(), None).of(None);
    // One that the session itself starts is an ordinary choice.
    agent(home.path(), "chosen", "claude", 50_000);
    close(look().net_tokens.unwrap(), 80_000.0);
    agent(home.path(), "asked", "claude", 30_000);
    let light = home.path().join("projects/p/s/subagents/light.jsonl");
    let launch = json!([{"type": "tool_use", "id": "by-asked", "name": "Agent", "input": {}}]);
    add_line(&light, &said("light-2", [0, 0, 10_000, 0], launch));
    let found = look();
    assert_eq!(found.parts.full_agent_runs, 1);
    assert_eq!(found.ordinary.runs, MIN_RUNS + 1);
    // Its start on both of its calls.
    close(found.net_tokens.unwrap(), 80_000.0 - 60_000.0);
}

#[test]
fn a_light_run_that_is_done_again_was_a_waste() {
    let said_so = json!([{"type": "text", "text": "Done part.\nNEEDS_FULL_AGENT: relaunch"}]);
    let form = json!([{"type": "tool_use", "id": "x", "name": "StructuredOutput",
        "input": {"needs_full": "a browser"}}]);
    for end in [said_so, form] {
        let home = twenty_and_one();
        let light = home.path().join("projects/p/s/subagents/light.jsonl");
        add_line(&light, &said("light-3", [0, 0, 11_000, 0], end));
        let found = savings::measure(home.path(), None).of(None);
        assert_eq!(found.parts.done_again_runs, 1);
        close(found.net_tokens.unwrap(), -31_000.0);
    }
}

#[test]
fn what_memorie_adds_is_taken_off_for_every_call_that_carried_it() {
    let home = twenty_and_one();
    let session = home.path().join("projects/p/s.jsonl");
    let hook = |text: String| {
        json!({"type": "attachment", "attachment": {"type": "hook_additional_context", "content": [text]}})
            .to_string()
    };
    // 2,200 characters are 1,000 tokens.
    let own = format!("<memorie>{}", "x".repeat(2_191));
    for line in [
        hook(own.clone()),
        hook("y".repeat(50_000)),
        said("main2", [0, 1_000, 100_000, 0], tool("t", "mcp__memorie__memory_map", json!({}))),
        result("t", &"z".repeat(4_400)),
        said("main3", [0, 2_000, 101_000, 0], json!([])),
    ] {
        add_line(&session, &line);
    }
    let shape = json!({"type": "api-request-shape", "shape": {"tools": [
        {"name": "Bash", "description": "b".repeat(9_000)},
        {"name": "mcp__memorie__memory_map"}]}});
    let whole = json!({"name": "mcp__memorie__memory_map"}).to_string().len() as f64 / 2.2;
    add_line(&session, &shape.to_string());
    let found = savings::measure(home.path(), None).of(None);
    // The call that only asked for the map counts whole. The next one carried the hook's text, the answer and
    // the question, and the tool went with the first and the last.
    let added = 101_000.0 + 1_000.0 + 2_000.0 + 2.0 / 2.2 + whole * 2.0;
    close(found.parts.added.sent, added);
    close(found.net_tokens.unwrap(), 80_000.0 - added);
    let by_folder = savings::measure(home.path(), None).totals_by_folder();
    assert_eq!(by_folder["p"].saved, (80_000.0 - added).round() as i64);

    // A project that only paid counts too, or all of them together would claim more than was saved.
    let project = home.path().join("projects/only-paid");
    std::fs::create_dir_all(&project).unwrap();
    let other = std::fs::read_to_string(&session).unwrap().replace("\"id\":\"", "\"id\":\"other-");
    std::fs::write(project.join("s.jsonl"), other).unwrap();
    let found = savings::measure(home.path(), None);
    let by_folder = found.totals_by_folder();
    assert!(by_folder["only-paid"].saved < 0, "{by_folder:?}");
    let all = found.totals(None).unwrap();
    assert!((by_folder.values().map(|one| one.saved).sum::<i64>() - all.saved).abs() <= 1);
    assert_eq!(by_folder.values().map(|one| one.spent).sum::<u64>(), all.spent);
}

#[test]
fn what_a_new_chat_is_given_counts_unless_it_stood_in_for_reading() {
    let file = |name: &str, size: usize| format!("\n== {name} (whole file)\n{}", "x".repeat(size));
    let text = format!("The map is shared.\n<memorie-carry-on>\nFiles.{}{}{}", file("src/a.py", 100), file("src/b.py", 200), file("src/c.py", 400));
    let all = text.chars().count();
    let hook = json!({"type": "attachment", "attachment": {"type": "hook_additional_context", "content": [text]}}).to_string();
    let edit = |name: &str| tool("t", "Edit", json!({"file_path": format!("/work/{name}")}));
    let of = |calls: &[(&str, Value)]| {
        let lines = calls.iter().map(|(id, tools)| said(id, [0, 1_000, 0, 0], tools.clone()));
        let lines: Vec<String> = std::iter::once(hook.clone()).chain(lines).collect();
        read::session(lines.join("\n").as_bytes()).0.calls[0].own_chars
    };
    assert_eq!(of(&[("1", json!([]))]), all, "a chat that uses none of it paid for all of it");
    // Changed at once, opened again before the change, and never touched.
    let calls = [("1", edit("src/a.py")), ("2", tool("r", "Read", json!({"file_path": "/work/src/b.py"}))), ("3", edit("src/b.py"))];
    assert_eq!(of(&calls), all - 100);
}

#[test]
fn a_run_resumed_as_light_did_not_start_smaller() {
    let home = twenty_and_one();
    agent(home.path(), "resumed", "general-purpose", 50_000);
    let resumed = home.path().join("projects/p/s/subagents/resumed.jsonl");
    let light = json!({"type": "attachment", "attachment": {"type": "prompt_snapshot", "systemPrompt": [read::LIGHT_MARK]}});
    add_line(&resumed, &light.to_string());
    add_line(&resumed, &said("resumed-3", [0, 10_000, 0, 0], json!([])));
    let found = savings::measure(home.path(), None).of(None);
    assert_eq!((found.light.runs, found.ordinary.runs), (1, MIN_RUNS + 1));
    close(found.net_tokens.unwrap(), 80_000.0);
}

#[test]
fn savings_and_costs_count_from_the_same_moment() {
    let home = twenty_and_one();
    let data = tempfile::tempdir().unwrap();
    let at = |line: String, time: &str| line.replacen('{', &format!("{{\"timestamp\":\"{time}\","), 1);
    let (before, after) = ("2030-01-01T00:00:00Z", "2030-01-01T02:00:00Z");
    // A light run from before, larger than usual, and a chat that goes on afterwards.
    agent(home.path(), "early", "light", 90_000);
    let early = home.path().join("projects/p/s/subagents/early.jsonl");
    let lines = std::fs::read_to_string(&early).unwrap();
    let lines: Vec<String> = lines.lines().map(|line| at(line.to_string(), before)).collect();
    std::fs::write(&early, lines.join("\n")).unwrap();
    let session = home.path().join("projects/p/s.jsonl");
    let hook = json!({"type": "attachment", "attachment": {"type": "hook_additional_context",
        "content": [format!("<memorie>{}", "x".repeat(2_191))]}});
    add_line(&session, &hook.to_string());
    for (id, time) in [("m2", before), ("m3", before), ("m4", after)] {
        add_line(&session, &at(said(id, [0, 0, 100_000, 0], json!([])), time));
    }
    let look = || savings::measure(home.path(), Some(data.path())).of(None);
    let all = look();
    assert_eq!((all.light.runs, all.since), (2, None));
    close(all.net_tokens.unwrap(), 80_000.0 - 80_000.0 - 3_000.0);

    let settings = home.path().join("settings.json");
    let note = |about: Value| {
        let notes = json!({settings.to_str().unwrap(): about});
        std::fs::write(data.path().join("savings.json"), notes.to_string()).unwrap();
    };
    note(json!({"since": read::seconds("2030-01-01T01:00:00Z")}));
    let found = look();
    assert_eq!(found.light.runs, 1);
    // The old text still costs in the calls that came after.
    close(found.parts.added.sent, 1_000.0);
    close(found.parts.added_before.sent, 2_000.0);
    close(found.net_tokens.unwrap(), 79_000.0);
    let text = savings::text(&found).unwrap();
    assert!(text.contains("Before that day, Memorie added 2k that are not in these figures"), "{text}");
    // A note from a version without the time: when it was written.
    note(json!({"keys": {}}));
    assert!(look().since.is_some_and(|since| since > 1_700_000_000.0));
}

#[test]
fn ordinary_starts_do_not_include_what_memorie_adds() {
    let home = twenty_and_one();
    let dir = home.path().join("projects/p/s/subagents");
    let hook = json!({"type": "attachment", "attachment": {"type": "hook_additional_context",
        "content": [format!("Memorie: {}", "x".repeat(21_991))]}})
    .to_string();
    for n in 0..MIN_RUNS {
        let file = dir.join(format!("o{n}.jsonl"));
        let old = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, format!("{hook}\n{old}")).unwrap();
    }
    let found = savings::measure(home.path(), None).of(None);
    assert_eq!(found.replaced_start, Some(40_000.0));
    close(found.parts.smaller_starts.sent, 60_000.0);
    // And that text was paid on both calls of each.
    close(found.parts.added.sent, 10_000.0 * 2.0 * MIN_RUNS as f64);
}

#[test]
fn the_savings_cache_is_used_checked_and_private() {
    let home = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    for n in 0..MIN_RUNS {
        agent(home.path(), &format!("o{n}"), "claude", 50_000);
    }
    agent(home.path(), "light", "light", 10_000);
    let look = |project| savings::measure(home.path(), Some(data.path())).of(project);
    let first = look(None);
    let file = std::fs::read_dir(data.path()).unwrap().next().unwrap().unwrap().path();
    let kept = std::fs::read_to_string(&file).unwrap();
    assert!(!kept.contains("PRIVATE") && !kept.contains("projects"), "{kept}");
    // A cached start is believed while its file is the same.
    std::fs::write(&file, kept.replace("\"start\":10000.0", "\"start\":20000.0")).unwrap();
    close(look(None).net_tokens.unwrap(), 60_000.0);
    // Another project has nothing, and does not empty the cache.
    assert_eq!(look(Some(Path::new("/none"))).net_tokens, None);
    close(look(None).net_tokens.unwrap(), 60_000.0);
    // A changed file is read again.
    agent(home.path(), "light", "light", 9_000);
    close(look(None).net_tokens.unwrap(), 82_000.0);
    // A broken cache is made again.
    std::fs::write(&file, "{").unwrap();
    close(look(None).net_tokens.unwrap(), 82_000.0);
    agent(home.path(), "light", "light", 10_000);
    assert_eq!(look(None), first);
    assert!(run(home.path(), None, &strings(&["--savings", "--days", "3"])).is_err());
    let json = run(home.path(), None, &strings(&["--savings", "--json"])).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&json).unwrap()["net_tokens"], 80_000.0);
}

#[test]
fn temporary_projects_are_left_out_unless_asked_for() {
    for name in ["-tmp-x", "-private-tmp", "-private-var-folders-ab-T-x", "C--Users-me-AppData-Local-Temp-x"] {
        assert!(read::is_temporary(name), "{name}");
    }
    assert!(read::is_temporary(&read::folder_name(&std::env::temp_dir().join("x"))));
    for name in ["-Users-me-app", "-tmpfiles", "-home-me-tmp-app", "p"] {
        assert!(!read::is_temporary(name), "{name}");
    }

    let home = twenty_and_one();
    let projects = home.path().join("projects");
    std::fs::rename(projects.join("p"), projects.join("-tmp-bench")).unwrap();
    assert_eq!(savings::measure(home.path(), None).of(None), Savings::default());
    assert!(run(home.path(), None, &[]).unwrap().starts_with("No sessions"));
    let one = projects.join(read::folder_name(Path::new("/tmp/none/bench")));
    std::fs::rename(projects.join("-tmp-bench"), one).unwrap();
    let asked = run(home.path(), None, &strings(&["--project", "/tmp/none/bench"])).unwrap();
    assert!(asked.contains("22 sessions"), "{asked}");
}

#[test]
fn the_usual_start_needs_real_sessions() {
    let home = tempfile::tempdir().unwrap();
    assert_eq!(usual_start(home.path(), 7), None);
    let write = |folder: &str, name: &str, start: u64, calls: usize| {
        let dir = home.path().join("projects").join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        // The first message is written twice, once per block.
        let mut lines = vec![said("m0", [0, start, 0, 1], json!([])); 2];
        lines.extend((1..calls).map(|n| said(&format!("m{n}"), [0, 5, 900_000, 1], json!([]))));
        std::fs::write(dir.join(format!("{name}.jsonl")), lines.join("\n")).unwrap();
    };
    for (n, start) in [10_000, 20_000, 30_000, 40_000].into_iter().enumerate() {
        write("p", &n.to_string(), start, 2);
    }
    // Too short, a benchmark and a subagent.
    write("p", "short", 1, 1);
    write("-private-tmp-bench", "b", 1, 9);
    write("p/s/subagents", "agent", 1, 9);
    assert_eq!(usual_start(home.path(), 7), None);
    write("q", "fifth", 50_000, 3);
    assert_eq!(usual_start(home.path(), 7), Some(30_000));
}

/// The memory of a project where the hook noted the sizes of these outputs.
fn note_cuts(data: &Path, chat: &str, sizes: &[(i64, i64)]) {
    let dir = data.join("projects/one");
    std::fs::create_dir_all(&dir).unwrap();
    let memory = rusqlite::Connection::open(dir.join("memory.db")).unwrap();
    memory.execute_batch("CREATE TABLE IF NOT EXISTS usage (ts INTEGER, session TEXT, kind TEXT, chars_in INTEGER, chars_out INTEGER)").unwrap();
    for (whole, shown) in sizes {
        memory.execute("INSERT INTO usage VALUES (1, ?1, 'condense', ?2, ?3)", rusqlite::params![chat, whole, shown]).unwrap();
    }
}

fn shortened(chars: usize) -> String {
    let mark = "\n[shortened by Memorie; full output: memorie show 7]";
    format!("{}{mark}", "x".repeat(chars - mark.len()))
}

#[test]
fn a_shortened_output_saves_on_every_call_until_the_chat_is_compacted() {
    let home = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let dir = home.path().join("projects/p");
    std::fs::create_dir_all(&dir).unwrap();
    // The same shown length in another chat, one that Claude Code would have cut itself, and two alike.
    note_cuts(data.path(), "other", &[(900_000, 1_000)]);
    note_cuts(data.path(), "chat", &[(9_000, 1_000), (30_000, 2_000), (7_000, 3_000), (5_000, 3_000)]);
    let bash = |id: &str| tool(id, "Bash", json!({"command": "cargo test"}));
    let compacted = json!({"type": "system", "subtype": "compact_boundary"}).to_string();
    let lines = [
        json!({"type": "user", "sessionId": "chat", "message": {"content": "go"}}).to_string(),
        said("a", [0, 50_000, 0, 10], bash("1")),
        result("1", &format!("{}\nShell cwd was reset to /x", shortened(1_000))),
        said("b", [0, 1_000, 50_000, 10], bash("2")),
        result("2", &shortened(2_000)),
        said("c", [0, 1_000, 51_000, 10], bash("3")),
        result("3", &shortened(4_000)),
        said("d", [0, 1_000, 52_000, 10], json!([])),
        compacted,
        said("e", [0, 9_000, 0, 10], bash("4")),
        result("4", &shortened(3_000)),
        said("f", [0, 1_000, 9_000, 10], bash("5")),
        result("5", &format!("{}\nline\nline", shortened(1_000))),
        said("g", [0, 1_000, 10_000, 10], json!([])),
    ];
    std::fs::write(dir.join("chat.jsonl"), lines.join("\n")).unwrap();
    let found = savings::measure(home.path(), Some(data.path())).of(None);
    // 8,000 characters on b, c and d. After compacting, the smaller of two alike, 2,000 on f and g.
    assert_eq!(found.parts.shortened_outputs, 2);
    close(found.parts.shortened.sent, 2_000.0 * 3.0 + 500.0 * 2.0);
    let totals = found.totals();
    assert_eq!(totals.saved, 7_000);
    assert_eq!(found.percent, totals.percent());
    let text = savings::text(&found).unwrap();
    assert!(text.contains("7k not sent because long command outputs were shortened, 2 of them"), "{text}");
}

#[test]
fn spent_counts_each_call_once_and_from_the_install() {
    let home = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let write = |file: &str, lines: &[String]| {
        let file = home.path().join("projects").join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, lines.join("\n")).unwrap();
    };
    let at = |line: String, hour: u32| line.replacen('{', &format!("{{\"timestamp\":\"2030-01-01T{hour:02}:00:00Z\","), 1);
    let turn = |id: &str, hour: u32, usage| at(said(id, usage, json!([])), hour);
    let notes = json!({home.path().join("settings.json").to_str().unwrap(): {"since": read::seconds("2030-01-01T05:00:00Z")}});
    std::fs::write(data.path().join("savings.json"), notes.to_string()).unwrap();
    let start = [turn("old", 1, [1, 1, 1, 1]), turn("a", 6, [1, 0, 0, 1]), turn("a", 6, [1, 20, 300, 4_000])];
    // Two forks share the beginning and go on differently.
    write("p/one.jsonl", &[&start[..], &[turn("b", 7, [0, 0, 10_000, 0]), turn("b2", 7, [0, 0, 10_000, 0])]].concat());
    write("p/two.jsonl", &[&start[..], &[turn("c", 8, [0, 0, 200_000, 0])]].concat());
    write("p/one/subagents/workflows/w/s.jsonl", &[turn("s", 8, [0, 0, 3_000_000, 0])]);
    std::fs::write(home.path().join("projects/p/one/subagents/workflows/w/s.meta.json"), r#"{"agentType":"x"}"#).unwrap();
    write("q/moved.jsonl", &[turn("old", 1, [1, 1, 1, 1]), turn("d", 9, [0, 0, 50_000_000, 0])]);
    write("-private-tmp-x/t.jsonl", &[turn("t", 9, [0, 0, 900_000_000, 0])]);
    let measured = savings::measure(home.path(), Some(data.path()));
    let folders = measured.totals_by_folder();
    assert_eq!((folders["p"].spent, folders["q"].spent, folders.len()), (3_224_321, 50_000_000, 2));
    assert_eq!(measured.totals(None).unwrap().spent, 53_224_321);
    // The same from the cache.
    assert_eq!(savings::measure(home.path(), Some(data.path())).totals_by_folder(), folders);
}

#[test]
fn without_the_savings_a_chat_counts_once_memorie_is_in_it() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("projects/p");
    std::fs::create_dir_all(&dir).unwrap();
    let hook = json!({"type": "attachment", "attachment": {"type": "hook_additional_context", "content": ["<memorie>hello"]}}).to_string();
    let lines = [said("a", [0, 0, 10, 0], json!([])), hook, said("b", [0, 0, 500, 1], json!([])), said("c", [0, 0, 600, 0], json!([]))];
    std::fs::write(dir.join("with.jsonl"), lines.join("\n")).unwrap();
    std::fs::write(dir.join("without.jsonl"), said("x", [0, 0, 9_000, 0], json!([]))).unwrap();
    let found = savings::measure(home.path(), None);
    assert_eq!(found.totals(None).unwrap().spent, 1_101);
    assert!(found.totals(None).unwrap().saved < 0);
    assert_eq!(found.totals(Some(Path::new("/none"))), None);
}

#[test]
fn calls_that_only_use_memorie_are_a_cost() {
    let lines = |name: &str, input: Value| [said("a", [0, 0, 1_000, 50], tool("t", name, input))].join("\n");
    let only = |name, input| read::session(Cursor::new(lines(name, input))).0.calls[0].only_own;
    for (name, input) in [
        ("mcp__memorie__memory_learn", json!({})),
        ("ToolSearch", json!({"query": "select:mcp__memorie__memory_map"})),
        ("Bash", json!({"command": "memorie show 12"})),
    ] {
        assert!(only(name, input), "{name}");
    }
    for (name, input) in [
        ("mcp__memorie__memory_gather", json!({})),
        ("ToolSearch", json!({"query": "select:WebFetch"})),
        ("Bash", json!({"command": "memorie --version"})),
        ("Bash", json!({"command": "cargo test -p memorie"})),
        ("Read", json!({})),
    ] {
        assert!(!only(name, input), "{name}");
    }
}

#[test]
fn the_line_never_calls_a_loss_a_saving() {
    for (spent, saved, text) in [
        (97_000_000, 3_000_000, "Spent 97.0M tokens, saved about 3.0M (3.0%, estimated)."),
        (1_000_000_000, 1_000, "Spent 1.00B tokens, saved about 1k (under 0.1%, estimated)."),
        (5_000, 0, "Spent 5k tokens. No saving yet."),
        (5_000, -2_000, "Spent 5k tokens. No saving yet: Memorie has added 2k more than it saved."),
    ] {
        assert_eq!(line(&Totals { spent, saved, ..Totals::default() }), text);
    }
}

#[test]
fn a_plan_is_replayed_by_type_of_chat() {
    let chat = |name: &str, agent: Option<&str>| {
        // 20k of start, then 30k more on each call: 20, 50, 80, ... 230k.
        let calls = (0..8).map(|n| call(&format!("{name}{n}"), if n == 0 { 20_000.0 } else { 30_000.0 }, if n == 0 { 0.0 } else { n as f64 * 30_000.0 - 10_000.0 }));
        Session { calls: calls.collect(), subagent: agent.is_some(), agent: agent.unwrap_or_default().into(), ..Session::default() }
    };
    let sessions = [chat("m", None), chat("c", Some("claude")), chat("e", Some("Explore"))];
    let mut plan = plan::Plan::default();
    for (option, value) in [("--window", "agents=300000,claude=193000"), ("--start", "main=10000"), ("--back", "20000"), ("--again", "2")] {
        plan.take(option, Some(&value.to_string())).unwrap();
    }
    let rows: std::collections::HashMap<_, _> = plan::rows(&sessions, &plan).into_iter().collect();
    let sent = |t: &crate::totals::Totals| t.input + t.cache_write + t.cache_read + t.output;
    // 20 + 50 + ... + 230 = 1000k, and 100 of output on each call.
    for row in rows.values() {
        close(sent(&row.now), 1_000_800.0);
    }
    close(sent(&rows["main"].then), 1_000_800.0 - 8.0 * 10_000.0);
    close(sent(&rows["Explore"].then), 1_000_800.0);
    // It compacts at 160k, so before the call that has 170k. Until then 20 + 50 + 80 + 110 + 140 = 400k. Making it reads
    // 140k and writes 5k. The call has 20k of start, 25k left, 5k given back (20000 / 4) and its own 30k: 80k. Two calls
    // of 80k are repeated, that add 2k each and write 300. The last two have 84k + 30k and 60k.
    let claude = &rows["claude"].then;
    assert_eq!(claude.compactions, 1);
    close(sent(claude), 400_000.0 + 140_000.0 + 80_000.0 + 2.0 * 80_000.0 + 2.0 * 2_000.0 + 114_000.0 + 144_000.0 + 8.0 * 100.0 + 5_000.0 + 600.0);
}

#[test]
fn a_plan_is_checked_and_shown_in_tokens_and_price() {
    let home = home();
    let ask = |args: &[&str]| run(home.path(), None, &strings(args));
    let text = ask(&["--simulate", "--window", "200000"]).unwrap();
    assert!(text.contains("tokens") && text.contains("price") && text.contains("main") && text.contains("unknown"), "{text}");
    let json: Value = serde_json::from_str(&ask(&["--simulate", "--start", "agents=1000", "--json"]).unwrap()).unwrap();
    assert_eq!(json["total"]["chats"], 2);
    assert!(json["total"]["tokens_percent"].as_f64().unwrap() < 0.0, "{json}");
    for wrong in [&["--window", "200000"][..], &["--simulate", "--window", "main=x"], &["--simulate", "--window", "90000"], &["--simulate", "--back", "5"], &["--simulate", "--start"]] {
        assert!(ask(wrong).is_err(), "{wrong:?}");
    }
}

#[test]
fn each_call_is_priced_by_its_model_and_the_kind_of_write() {
    let line = |id: &str, model: &str, hour: u64| {
        json!({"type": "assistant", "message": {"id": id, "model": model, "content": [], "usage": {"input_tokens": 100,
            "cache_creation_input_tokens": 1_000, "cache_creation": {"ephemeral_1h_input_tokens": hour},
            "cache_read_input_tokens": 10_000, "output_tokens": 10}}}).to_string()
    };
    for (model, hour, cost) in [
        ("claude-opus-5-6", 0, 100.0 + 1_250.0 + 500.0 + 50.0),
        ("claude-sonnet-5-5-20260901", 1_000, 100.0 + 2_000.0 + 500.0 + 50.0),
        ("claude-haiku-5-5", 0, 100.0 + 1_250.0 + 1_000.0 + 50.0),
        ("claude-opus-4-6", 1_000, 100.0 + 2_000.0 + 1_000.0 + 50.0),
    ] {
        let sessions = [read::session(line("a", model, hour).as_bytes()).0];
        close(reported(&sessions).cost(), cost);
        close(reported(&sessions).cost_reads_whole(), if hour > 0 { 12_150.0 } else { 11_400.0 });
        close(replay(&sessions, &Lever::default(), &ASSUMED).cost(), cost);
    }
}

#[test]
fn an_earlier_window_takes_the_place_of_a_later_compaction() {
    // 20k, then 60k more on each call up to 380k. Claude Code compacts there by itself and leaves 40k.
    let mut calls: Vec<Call> = (0..7).map(|n| call(&n.to_string(), if n == 0 { 20_000.0 } else { 60_000.0 }, if n == 0 { 0.0 } else { n as f64 * 60_000.0 - 40_000.0 })).collect();
    calls.push(Call { compacted: true, auto: Some(385_000.0), ..call("7", 40_000.0, 0.0) });
    let session = Session { calls, ..Session::default() };
    let mut plan = plan::Plan::default();
    plan.take("--window", Some(&"233000".to_string())).unwrap();
    let (_, row) = plan::rows(&[session], &plan).remove(0);
    let sent = |t: &crate::totals::Totals| t.input + t.cache_write + t.cache_read + t.output;
    // 20 + 80 + ... + 380 = 1400k, the summary call reads 380k and writes 5k, and 40k.
    close(sent(&row.now), 1_400_000.0 + 385_000.0 + 40_000.0 + 800.0);
    assert_eq!((row.compacted, row.then.compactions), (1, 2));
    // 20 + 80 + 140 + 200; those 200k read for a summary of 5k, then 20 + 25 left + 60 = 105k; 165k; read again for
    // another, then 105k. Claude Code's own does not come, so the last call sends 105k too.
    close(sent(&row.then), 440_000.0 + 205_000.0 + 105_000.0 + 165_000.0 + 170_000.0 + 105_000.0 + 105_000.0 + 800.0);
}

/// A subagent of 20k, 120k and 205k, compacted there to 30k, then 40k and 50k. In the first and in the last but
/// one it reads the same file.
fn compacted(home: &Path, kind: &str, trigger: &str, reads: bool) {
    agent(home, "long", kind, 20_000);
    let file = home.join("projects/p/s/subagents/long.jsonl");
    let first = std::fs::read_to_string(&file).unwrap().lines().next().unwrap().to_owned();
    // 4,400 characters are 2,000 tokens.
    let text: String = (0..100).map(|n| format!("{n:>6}\tline {n:>4} of a file with something in it\n").chars().chain("x".repeat(44).chars()).take(43).chain(['\n']).collect::<String>()).collect();
    let read = |id: &str| json!([{"type": "tool_use", "id": id, "name": "Read", "input": {"file_path": "a"}}]);
    let result = |id: &str| json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": id, "content": text}]}}).to_string();
    let none = json!([]);
    let mut lines = vec![first, said("1", [0, 20_000, 0, 0], read("r1")), result("r1")];
    lines.push(said("2", [0, 100_000, 20_000, 0], none.clone()));
    lines.push(said("3", [0, 85_000, 120_000, 0], none.clone()));
    lines.push(json!({"type": "system", "subtype": "compact_boundary", "compactMetadata": {"trigger": trigger, "preTokens": 205_000}}).to_string());
    lines.push(json!({"type": "user", "isCompactSummary": true, "message": {"content": "s".repeat(2_200)}}).to_string());
    lines.push(said("4", [0, 30_000, 0, 0], none.clone()));
    lines.push(said("5", [0, 10_000, 30_000, 0], if reads { read("r2") } else { none.clone() }));
    lines.extend(reads.then(|| result("r2")));
    lines.push(said("6", [0, 10_000, 40_000, 0], none));
    std::fs::write(file, lines.join("\n")).unwrap();
}

#[test]
fn an_earlier_compaction_saves_until_claude_code_would_compact() {
    let home = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let look = || savings::measure(home.path(), Some(data.path())).of(None);
    // Later calls would have sent 205k, 215k and 225k; the summary call read 205k and wrote 1k.
    compacted(home.path(), "whole", "auto", false);
    let found = look();
    assert_eq!(found.parts.earlier_compactions, 1);
    close(found.parts.earlier.sent, 3.0 * 175_000.0 - 206_000.0);
    close(found.net_tokens.unwrap(), 319_000.0);
    assert_eq!(found.totals().parts, [0, 319_000, 0, 0]);
    // The first two at the price of reads and the growth at that of writes; it wrote its 30k again.
    let other = 205_000.0 * 0.1 + 205_000.0 * 0.1 + 12_500.0 + 215_000.0 * 0.1 + 12_500.0;
    let real = 37_500.0 + 3_000.0 + 12_500.0 + 4_000.0 + 12_500.0;
    close(found.parts.earlier.weighted, other - real - 20_500.0 - 5_000.0);
    let text = savings::text(&found).unwrap();
    assert!(text.contains("319k because Memorie had long chats compacted earlier, 1 times"), "{text}");

    // A call that only read the file again would not have been made, and what it brought was still there.
    compacted(home.path(), "whole", "auto", true);
    let found = look();
    close(found.parts.read_again.sent, 40_000.0);
    close(found.parts.earlier.sent, 175_000.0 - 40_000.0 + (205_000.0 + 10_000.0 + 8_000.0 - 50_000.0) - 206_000.0);

    // With the person's own window it would have been compacted at 217k: the last call would have sent 30k, and
    // another summary call 216k.
    compacted(home.path(), "whole", "auto", false);
    std::fs::write(home.path().join("settings.json"), r#"{"autoCompactWindow": 250000}"#).unwrap();
    close(look().parts.earlier.sent, 175_000.0 + 175_000.0 + 216_000.0 + 30_000.0 - 50_000.0 - 206_000.0);
    // And with one of 230k just as it was.
    std::fs::write(home.path().join("settings.json"), r#"{"autoCompactWindow": 230000}"#).unwrap();
    assert_eq!(look().parts.earlier, Default::default());
}

#[test]
fn only_a_compaction_that_memorie_caused_counts() {
    let home = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let count = || savings::measure(home.path(), Some(data.path())).of(None).parts.earlier_compactions;
    // An agent without a window of Memorie, and one that was compacted by hand.
    compacted(home.path(), "claude", "auto", false);
    assert_eq!(count(), 0);
    compacted(home.path(), "whole", "manual", false);
    assert_eq!(count(), 0);
    // A window in the settings is for every chat, but only if Memorie wrote it.
    compacted(home.path(), "claude", "auto", false);
    let place = home.path().join("settings.json");
    std::fs::write(&place, r#"{"autoCompactWindow": 233000}"#).unwrap();
    assert_eq!(count(), 0);
    let notes = json!({place.to_str().unwrap(): {"keys": {"autoCompactWindow": 233_000}, "since": 1}});
    std::fs::write(data.path().join("savings.json"), notes.to_string()).unwrap();
    assert_eq!(count(), 1);
    // It stays counted when the window changes.
    std::fs::write(&place, r#"{"autoCompactWindow": 260000}"#).unwrap();
    std::fs::write(data.path().join("savings.json"), notes.to_string().replace("233000", "260000")).unwrap();
    assert_eq!(count(), 1);
    // One far from the point of that window has another cause.
    std::fs::remove_dir_all(data.path()).unwrap();
    std::fs::create_dir(data.path()).unwrap();
    std::fs::write(&place, r#"{"autoCompactWindow": 300000}"#).unwrap();
    std::fs::write(data.path().join("savings.json"), notes.to_string().replace("233000", "300000")).unwrap();
    assert_eq!(count(), 0);
}

#[test]
fn the_causes_name_the_largest_and_what_memorie_does_now() {
    let home = tempfile::tempdir().unwrap();
    for n in 0..3 {
        agent(home.path(), &format!("c{n}"), "claude", 50_000);
    }
    agent(home.path(), "l", "light", 10_000);
    agent(home.path(), "PRIVATE", "PRIVATE-agent", 20_000);
    let agents = home.path().join("agents");
    std::fs::create_dir(&agents).unwrap();
    std::fs::write(agents.join("general-purpose.md"), format!("---\nautoCompactWindow: 233000\n---\n{}", read::WHOLE_MARK)).unwrap();
    // One with a name of Claude Code, but of the person.
    std::fs::write(agents.join("claude.md"), "---\nautoCompactWindow: 233000\n---\nMine.").unwrap();
    // A subagent that waited six minutes and wrote its 50k again, with 1k that was new.
    let file = home.path().join("projects/p/s/subagents/c0.jsonl");
    std::fs::write(file, [dated("w1", "2030-01-01T10:00:00Z", 50_000, 0), dated("w2", "2030-01-01T10:06:00Z", 51_000, 0)].join("\n")).unwrap();
    let data = tempfile::tempdir().unwrap();
    let notes = json!({home.path().join("settings.json").to_str().unwrap(): {"since": 1}});
    std::fs::write(data.path().join("savings.json"), notes.to_string()).unwrap();
    let found = savings::measure(home.path(), Some(data.path())).of(None);
    let short: Vec<_> = found.causes.iter().map(|c| (c.chats, c.runs, c.calls, c.tokens, c.began_light, c.begin_light_now, c.compact_earlier_now)).collect();
    let waited = found.causes[0].tokens;
    assert!(waited >= 301_000, "{waited}");
    assert_eq!(short, [
        ("claude", 3, 6, waited, 0, false, false),
        ("main", 1, 1, 100_000, 0, false, false),
        ("other subagents", 1, 2, 40_000, 0, false, false),
        ("general-purpose", 1, 2, 20_000, 1, false, true),
    ]);
    assert_eq!((found.waits.calls, found.waits.rewritten), (1, 50_000));
    let text = savings::text(&found).unwrap();
    assert!(text.contains("'claude' subagents: 3 with 6 calls of 50k on average, starting at 50k, none light. Now: no change"), "{text}");
    assert!(text.contains("50k written to the cache again by subagents that had waited over 5 minutes, in 1 calls"), "{text}");
    assert!(!text.contains("PRIVATE"));
}

#[test]
fn what_an_earlier_compaction_saved_agrees_with_the_replay() {
    // One that grows from 20k to 350k, and the same work with a window: compacted after 200k, it leaves 45k.
    let sent = |id: usize, size: u64, fresh: u64| call(&id.to_string(), fresh as f64, (size - fresh) as f64);
    let long: Vec<Call> = (0..34).map(|n| sent(n, 20_000 + 10_000 * n as u64, if n == 0 { 20_000 } else { 10_000 })).collect();
    let mut plan = plan::Plan::default();
    plan.take("--window", Some(&"233000".to_string())).unwrap();
    let (_, row) = plan::rows(&[Session { calls: long, subagent: true, ..Session::default() }], &plan).remove(0);
    let all = |t: &crate::totals::Totals| t.input + t.cache_write + t.cache_read + t.output;
    let replayed = all(&row.now) - all(&row.then);
    close(replayed, 15.0 * 155_000.0 - 205_000.0);

    let home = tempfile::tempdir().unwrap();
    agent(home.path(), "a", "whole", 20_000);
    let file = home.path().join("projects/p/s/subagents/a.jsonl");
    let mut lines = vec![std::fs::read_to_string(&file).unwrap().lines().next().unwrap().to_owned()];
    lines.push(said("0", [0, 20_000, 0, 0], json!([])));
    lines.extend((1..19).map(|n| said(&n.to_string(), [0, 10_000, 10_000 + 10_000 * n, 0], json!([]))));
    lines.push(json!({"type": "system", "subtype": "compact_boundary", "compactMetadata": {"trigger": "auto", "preTokens": 201_000}}).to_string());
    lines.push(json!({"type": "user", "isCompactSummary": true, "message": {"content": "s".repeat(11_000)}}).to_string());
    lines.push(said("19", [0, 55_000, 0, 0], json!([])));
    lines.extend((20..34).map(|n| said(&n.to_string(), [0, 10_000, 55_000 + 10_000 * (n - 20), 0], json!([]))));
    std::fs::write(file, lines.join("\n")).unwrap();
    // What came with the call that was compacted cannot be told from what the compaction left, so it is not claimed.
    let measured = savings::measure(home.path(), None).of(None).parts.earlier.sent;
    close(measured, replayed - 15.0 * 10_000.0);
}
