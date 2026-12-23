//! What `install claude` changes to spend less, in a home folder of its own.
#![cfg(unix)]

use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Command, Stdio},
};

struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Self {
        let home = Self(tempfile::tempdir().unwrap());
        fs::create_dir_all(home.path("tools")).unwrap();
        fs::create_dir_all(home.path(".claude")).unwrap();
        // Stands in for Claude Code's own command.
        let script = "#!/bin/sh\nif [ \"$2\" = remove ]; then echo '{}' > \"$HOME/.claude.json\"; else printf \
                      '{\"mcpServers\":{\"memorie\":{\"command\":\"%s\",\"args\":[\"mcp\"]},\"files\":{\"command\":\"x\"}},\
                      \"claudeAiMcpEverConnected\":[\"claude.ai Google Drive\"]}' \"$7\" > \"$HOME/.claude.json\"; fi\n";
        fs::write(home.path("tools/claude"), script).unwrap();
        fs::set_permissions(home.path("tools/claude"), fs::Permissions::from_mode(0o755)).unwrap();
        home
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().canonicalize().unwrap().join(name)
    }

    fn agent(&self, name: &str) -> PathBuf {
        self.path(".claude/agents").join(name)
    }

    fn try_run(&self, words: &str) -> (bool, String) {
        let output = Command::new(env!("CARGO_BIN_EXE_memorie"))
            .args(words.split(' '))
            .current_dir(self.0.path())
            .env_clear()
            .env("HOME", self.path(""))
            .env("PATH", format!("{}:/usr/bin:/bin", self.path("tools").display()))
            .env("MEMORIE_HOME", self.path("data"))
            .output()
            .unwrap();
        (output.status.success(), String::from_utf8(output.stdout).unwrap() + &String::from_utf8(output.stderr).unwrap())
    }

    fn run(&self, words: &str) -> String {
        let (ok, text) = self.try_run(words);
        assert!(ok, "{words}: {text}");
        text
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Chats whose main session was offered these servers and called one of them, or none.
    fn chats(&self, servers: &[&str], used: Option<&str>) {
        let names: Vec<_> = servers.iter().map(|server| format!("mcp__{server}__list")).collect();
        let lines: Vec<_> = names.iter().map(|name| format!("{name}{}", " words".repeat(1000))).collect();
        let offer = json!({"type": "attachment", "attachment": {"type": "deferred_tools_delta", "addedNames": names, "addedLines": lines}});
        for chat in 0..4 {
            let call = used.filter(|_| chat == 2).map(|server| {
                json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": format!("mcp__{server}__list"), "input": {}}]}})
            });
            self.write(&format!(".claude/projects/-work/offer{chat}.jsonl"), &format!("{offer}\n{}\n", call.unwrap_or_default()));
        }
    }

    fn text(&self) -> Option<String> {
        fs::read_to_string(self.path(".claude/settings.json")).ok()
    }

    fn settings(&self) -> Value {
        serde_json::from_str(&self.text().unwrap()).unwrap()
    }
}

#[test]
fn it_is_the_default_and_comes_back_byte_for_byte() {
    let home = Home::new();
    for before in [
        None,
        Some("{}"),
        Some("{}\n"),
        Some("{\"a\":1}"),
        Some("{\n  \"model\": \"x\",\n  \"n\": 1e3\n}\n"),
        Some("{\r\n\t\"model\": \"x\",\r\n\t\"n\": 1.50\r\n}"),
        Some("{\n  \"skillOverrides\": {\"mine\": \"off\", \"debug\": \"on\", \"run\": \"name-only\"},\n  \"n\": 1e3\n}\n"),
        Some("{\n  \"skillOverrides\": {},\n  \"n\": 1e3\n}\n"),
        Some("{\n  \"skillOverrides\": {\n    \"loop\": \"name-only\"\n  }\n}\n"),
        Some("{\n  \"skillOverrides\": 7,\n  \"n\": 1e3\n}\n"),
    ] {
        fs::create_dir_all(home.path(".claude")).unwrap();
        let _ = fs::remove_file(home.path(".claude/settings.json"));
        if let Some(text) = before {
            home.write(".claude/settings.json", text);
        }
        let said = home.run("install claude");
        assert!(said.contains("light subagents; light workflow agents; skills listed by name. '--no-savings'"), "{said}");
        let once = home.text();
        let now = home.settings();
        assert_eq!(now["skillListingBudgetFraction"], 0.0001);
        assert!(now.get("autoCompactWindow").is_none(), "no chats to measure");
        assert!(now.get("agent").is_none());
        if now["skillOverrides"].is_object() {
            assert_eq!(now["skillOverrides"]["schedule"], "name-only");
        }
        assert!(now["skillOverrides"].get("claude-api").is_none());
        assert_ne!(now["skillOverrides"].get("debug"), Some(&Value::from("off")));

        home.run("install claude");
        assert_eq!(home.text(), once, "a second time changes nothing");
        home.chats(&["files", "mail"], None);
        home.run("install claude");
        assert_eq!(home.text(), once, "only when asked");
        home.run("install claude --window 150000 --lean-main");
        home.run("install claude");
        assert_eq!(home.settings()["autoCompactWindow"], 150_000);
        assert_eq!(home.settings()["agent"], "memorie-lean", "an update keeps what was chosen");
        fs::remove_dir_all(home.path(".claude/projects")).unwrap();
        home.run("install claude");
        assert!(home.settings().get("agent").is_none(), "nothing is known to be unused");
        assert!(!home.agent("memorie-full.md").exists());
        assert_eq!(home.settings()["autoCompactWindow"], 150_000);

        home.run("uninstall claude");
        assert_eq!(home.text().as_deref(), before);
        assert!(!home.agent("").exists());
        assert!(!home.path("data/savings.json").exists() && !home.path("data/agents.json").exists());
    }
}

#[test]
fn only_the_memory_when_asked() {
    let home = Home::new();
    home.write(".claude/settings.json", "{\n  \"a\": 1\n}\n");
    home.run("install claude --no-savings");
    let memory = home.text();
    assert!(home.settings().get("hooks").is_some() && home.settings().as_object().unwrap().len() == 2);
    assert!(!home.agent("").exists());

    // An update keeps that choice, and only an explicit yes changes it.
    assert!(home.run("install claude").contains("Only the memory, as you chose"));
    assert_eq!(home.text(), memory);
    home.run("open .");
    assert!(home.run("status").contains("savings: off, as you chose"));
    // The costs of the memory count from the first install, whatever is turned on or off later.
    let since = || {
        let notes: Value = serde_json::from_str(&fs::read_to_string(home.path("data/savings.json")).unwrap()).unwrap();
        notes.as_object().unwrap().values().next().unwrap()["since"].as_u64().unwrap()
    };
    let first = since();
    std::thread::sleep(std::time::Duration::from_millis(1_100));
    home.run("install claude --savings");
    assert_eq!(since(), first);
    assert!(home.agent("general-purpose.md").exists());
    home.run("install claude --no-savings");
    assert_eq!(since(), first);
    assert_eq!(home.text(), memory);
    assert!(!home.agent("").exists());
    home.run("uninstall claude");
    assert_eq!(home.text().as_deref(), Some("{\n  \"a\": 1\n}\n"));
    assert!(!home.path("data/savings.json").exists());
}

#[test]
fn what_the_person_deleted_does_not_come_back() {
    let home = Home::new();
    let before = "{\n  \"a\": 1\n}\n";
    home.write(".claude/settings.json", before);
    home.chats(&["files", "mail"], None);
    home.run("install claude --lean-main --window 150000");
    let whole = home.settings();
    let mut left = whole.clone();
    for key in ["autoCompactWindow", "skillListingBudgetFraction", "agent"] {
        assert!(left.as_object_mut().unwrap().shift_remove(key).is_some(), "{key}");
    }
    left["skillOverrides"].as_object_mut().unwrap().remove("loop");
    left["hooks"].as_object_mut().unwrap().shift_remove("PreToolUse");
    home.write(".claude/settings.json", &format!("{left:#}\n"));
    fs::remove_file(home.agent("general-purpose.md")).unwrap();
    for _ in 0..3 {
        let said = home.run("install claude");
        assert!(said.contains("What you deleted of these stays out"), "{said}");
        let now = home.settings();
        assert!(["autoCompactWindow", "skillListingBudgetFraction", "agent"].iter().all(|key| now.get(key).is_none()), "{now}");
        assert!(now["skillOverrides"].get("loop").is_none() && now["skillOverrides"]["run"] == "name-only");
        assert!(!now.to_string().contains("hook launch"));
        assert!(!home.agent("general-purpose.md").exists() && !home.agent("memorie-lean.md").exists());
    }
    home.run("install claude --savings --lean-main --window 150000");
    assert_eq!(home.settings(), whole);
    assert!(home.agent("general-purpose.md").exists() && home.agent("memorie-full.md").exists());
    home.run("uninstall claude");
    assert_eq!(home.text().as_deref(), Some(before));
}

#[test]
fn what_the_person_chose_stays() {
    let home = Home::new();
    for (theirs, place) in [
        ("{\n  \"autoCompactWindow\": 500000\n}\n", "(autoCompactWindow)"),
        ("{\n  \"env\": {\"CLAUDE_CODE_AUTO_COMPACT_WINDOW\": \"300k\"}\n}\n", "(env.CLAUDE_CODE_AUTO_COMPACT_WINDOW)"),
        ("{\n  \"modelSettings\": {\"m\": {\"autoCompactWindow\": \"auto\"}}\n}\n", "(modelSettings.m.autoCompactWindow)"),
        ("{\n  \"skillListingBudgetFraction\": 0.02\n}\n", "(skillListingBudgetFraction)"),
        ("{\n  \"env\": {\"SLASH_COMMAND_TOOL_CHAR_BUDGET\": \"9\"}\n}\n", "(env.SLASH_COMMAND_TOOL_CHAR_BUDGET)"),
        ("{\n  \"agent\": \"mine\"\n}\n", "(agent)"),
    ] {
        home.write(".claude/settings.json", theirs);
        let said = home.run("install claude --window 150000 --lean-main");
        assert!(said.contains(place) && said.contains("was not changed"), "{said}");
        let before: Value = serde_json::from_str(theirs).unwrap();
        for (key, value) in before.as_object().unwrap() {
            assert_eq!(&home.settings()[key], value);
        }
        home.run("uninstall claude");
        assert_eq!(home.text().as_deref(), Some(theirs));
    }

    // Changed after the install, so it is theirs.
    home.write(".claude/settings.json", "{\n  \"a\": 1\n}\n");
    home.run("install claude --window 200000");
    let changed = home.text().unwrap().replace("200000", "250000").replace("\"loop\":\"name-only\"", "\"loop\":\"off\"");
    home.write(".claude/settings.json", &changed);
    home.run("install claude");
    home.run("uninstall claude");
    assert_eq!(home.settings(), json!({"skillOverrides": {"loop": "off"}, "autoCompactWindow": 250_000, "a": 1}));
}

#[test]
fn agents_with_the_same_name_are_respected() {
    let home = Home::new();
    home.run("install claude");
    assert!(home.agent("general-purpose.md").exists());
    // The person's own arrives later, in any file: ours leaves, so that only one has the name.
    home.write(".claude/agents/team/any-file.md", "---\nname: general-purpose\ndescription: mine\n---\nMine.\n");
    let said = home.run("install claude");
    assert!(said.contains("your own agent 'general-purpose'") && !said.contains("light subagents;"), "{said}");
    assert!(!home.agent("general-purpose.md").exists());
    home.run("uninstall claude");
    assert!(home.agent("team/any-file.md").exists());

    // One of ours that the person edited is theirs from then on.
    let home = Home::new();
    home.run("install claude");
    let text = fs::read_to_string(home.agent("general-purpose.md")).unwrap() + "And mine.\n";
    home.write(".claude/agents/general-purpose.md", &text);
    home.run("install claude");
    home.run("uninstall claude");
    assert_eq!(fs::read_to_string(home.agent("general-purpose.md")).unwrap(), text);
}

#[test]
fn a_link_of_the_person_stays_even_when_it_leads_nowhere() {
    let home = Home::new();
    fs::create_dir_all(home.agent("")).unwrap();
    std::os::unix::fs::symlink("/not/mounted/now.md", home.agent("general-purpose.md")).unwrap();
    assert!(home.run("install claude").contains("so it was not changed"));
    home.run("uninstall claude");
    assert!(home.agent("general-purpose.md").is_symlink());

    // One that leaves the home folder: Memorie writes nothing there, and can still be removed.
    let home = Home::new();
    std::os::unix::fs::symlink("/usr", home.path(".claude/agents")).unwrap();
    assert!(home.run("install claude").contains("The savings were not changed"));
    home.run("uninstall claude");
    assert!(home.text().is_none() && home.path(".claude/agents").is_symlink());
}

#[test]
fn settings_that_cannot_be_read_stop_the_uninstall_whole() {
    let home = Home::new();
    home.write(".claude/settings.json", "{\n  \"a\": 1\n}\n");
    home.run("install claude");
    let broken = home.text().unwrap().replacen('{', "{ // mine\n", 1);
    home.write(".claude/settings.json", &broken);
    assert!(home.try_run("uninstall claude").1.contains("nothing was changed"));
    assert_eq!(home.text().unwrap(), broken);
    assert!(home.agent("general-purpose.md").exists());
}

#[test]
fn an_older_install_is_taken_over_and_removed_whole() {
    let home = Home::new();
    let before = "{\n  \"model\": \"x\"\n}\n";
    // As the version before wrote it with `--lean`: fewer hooks, and a note of its own.
    let hook = "{\"hooks\":[{\"type\":\"command\",\"command\":\"/old/memorie hook claude\",\"timeout\":10}]}";
    for hooks in [
        format!("\"hooks\": {{\"SessionStart\":[{hook}],\"Stop\":[{hook}]}},"),
        format!("\"hooks\": {{\n    \"SessionStart\": [\n      {hook}\n    ],\n    \"Stop\": [\n      {hook}\n    ]\n  }},"),
    ] {
        home.write(".claude/settings.json", &format!("{{\n  \"autoCompactWindow\": 200000,\n  {hooks}\n  \"model\": \"x\"\n}}\n"));
        home.write("data/lean.json", &json!({"file": home.path(".claude/settings.json"), "window": 200_000}).to_string());
        let said = home.run("install claude");
        assert!(home.settings().get("autoCompactWindow").is_none() && !said.contains("was not changed"), "{said}");
        assert!(!home.text().unwrap().contains("/old/memorie"));
        home.run("uninstall claude");
        assert_eq!(home.text().as_deref(), Some(before));
        assert!(!home.path("data/lean.json").exists());
    }
}

#[test]
fn each_folder_of_claude_code_is_known_apart() {
    let home = Home::new();
    let other = |words: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_memorie"))
            .args(words.split(' '))
            .env_clear()
            .env("HOME", home.path(""))
            .env("PATH", format!("{}:/usr/bin:/bin", home.path("tools").display()))
            .env("MEMORIE_HOME", home.path("data"))
            .env("CLAUDE_CONFIG_DIR", home.path("other"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    home.write("other/settings.json", "{\"a\":1}\n");
    other("install claude");
    home.run("install claude");
    other("uninstall claude");
    assert_eq!(fs::read_to_string(home.path("other/settings.json")).unwrap(), "{\"a\":1}\n");
    assert!(home.run("install claude").contains("skills listed by name") && home.agent("general-purpose.md").exists());
    home.run("uninstall claude");
    assert!(home.text().is_none());
}

#[test]
fn the_main_session_leaves_out_only_what_it_never_used() {
    let home = Home::new();
    home.chats(&["files", "mail", "claude_ai_Google_Drive"], Some("mail"));
    home.run("install claude --lean-main");
    let main = || fs::read_to_string(home.agent("memorie-lean.md")).unwrap();
    assert!(main().contains("\ndisallowedTools: mcp__claude_ai_Google_Drive, mcp__files\n"), "{}", main());
    assert!(main().ends_with("\n---\n") && !main().contains("\ntools:"));
    let full = fs::read_to_string(home.agent("memorie-full.md")).unwrap();
    assert!(full.contains("\nname: memorie-full\n") && !full.contains("\ntools:") && !full.contains("isallowed"));
    assert!(full.contains("Google Drive, files") && !full.contains("mail"), "{full}");
    home.run("open .");
    let status = home.run("status");
    assert!(status.contains("savings: light subagents") && status.contains("main session without 2 connectors"), "{status}");

    // Needed once through the other agent: the next install gives it back to the main session.
    let call = json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": "mcp__files__list", "input": {}}]}});
    home.write(".claude/projects/-work/offer0/subagents/agent-a.jsonl", &format!("{call}\n"));
    home.write(".claude/projects/-work/offer0/subagents/agent-a.meta.json", "{\"agentType\":\"memorie-full\"}");
    home.run("install claude");
    assert!(main().contains("\ndisallowedTools: mcp__claude_ai_Google_Drive\n"), "{}", main());
    home.run("uninstall claude");
    assert!(home.run("status").contains("savings: none"));
}

#[test]
fn wrong_options_change_nothing() {
    let home = Home::new();
    for words in ["install codex --window 150000", "install claude --window 50000", "install claude --no-savings --window 150000", "install claude --no-savings --lean-main", "install claude --no-savings --savings"] {
        assert!(!home.try_run(words).0, "{words}");
        assert!(home.text().is_none() && !home.agent("").exists());
    }
}

#[test]
fn launches_start_light() {
    let home = Home::new();
    let ask = |tool: &str, input: Value| -> Value {
        let mut child = Command::new(env!("CARGO_BIN_EXE_memorie"))
            .args(["hook", "launch"])
            .env_clear()
            .env("HOME", home.path(""))
            .env("MEMORIE_HOME", home.path("data"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let text = json!({"tool_name": tool, "tool_input": input, "cwd": home.path("work"), "transcript_path": home.path("chat.jsonl")}).to_string();
        child.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
        let answer: Value = serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap();
        assert!(answer["hookSpecificOutput"].get("permissionDecision").is_none());
        answer["hookSpecificOutput"]["updatedInput"].clone()
    };
    let named = json!({"prompt": "use mcp__files__list", "description": "d", "subagent_type": "general-purpose"});
    let script = json!({"script": "export const meta = {name: 'm'}\nreturn await agent('a')", "args": [1]});
    assert!(ask("Workflow", script.clone()).is_null(), "not installed");
    home.run("install claude");
    // A chat that does not say it has a type with every tool keeps the type it asked for.
    assert!(ask("Agent", named.clone()).is_null());
    let types = |list: Value| json!({"type": "attachment", "attachment": {"type": "agent_listing_delta", "addedTypes": list}}).to_string();
    for (list, kind) in [(json!(["Explore"]), Value::Null), (json!(["Explore", "memorie-full"]), "memorie-full".into()), (json!(["memorie-full", "claude"]), "claude".into())] {
        home.write("chat.jsonl", &format!("{{}}\n{}\n", types(list)));
        assert_eq!(ask("Agent", named.clone())["subagent_type"], kind);
    }
    // A skill of this chat that the task names: the short type has none.
    let listing = json!({"type": "attachment", "attachment": {"type": "skill_listing", "names": ["dataviz"], "content": "- dataviz"}});
    home.write("chat.jsonl", &format!("{listing}\n{}\n", types(json!(["claude"]))));
    assert_eq!(ask("Agent", json!({"prompt": "use the dataviz skill"}))["subagent_type"], "claude");
    assert!(ask("Agent", json!({"prompt": "use the other skill"})).is_null());
    let full = ask("Agent", named.clone());
    assert_eq!((&full["subagent_type"], &full["description"]), (&"claude".into(), &"d".into()));
    assert!(ask("Agent", json!({"prompt": "fix a test"})).is_null());
    assert!(ask("Agent", json!({"prompt": "use mcp__files__list", "subagent_type": "Explore"})).is_null());
    let light = ask("Workflow", script);
    assert!(light["script"].as_str().unwrap().contains("return await __light('a')\n") && light["args"][0] == 1);
    assert!(ask("Workflow", json!({"script": "export const meta = {}\nagent(1)", "resumeFromRunId": "r"})).is_null());
    assert!(ask("Workflow", json!({"scriptPath": "/x.js"})).is_null());

    // A rule about a type of agent was decided for that type, so nothing changes to another one.
    for (file, list) in [("work/.claude/settings.json", "ask"), ("work/.claude/settings.local.json", "deny"), (".claude/settings.local.json", "deny")] {
        home.write(file, &json!({"permissions": {list: ["Agent(general-purpose)"]}}).to_string());
        assert!(ask("Agent", named.clone()).is_null(), "{file}");
        assert!(ask("Workflow", json!({"script": "export const meta = {}\nagent('a')"})).is_null(), "{file}");
        fs::remove_file(home.path(file)).unwrap();
    }
    assert!(!ask("Agent", named.clone()).is_null());

    // Their own agent with the name of the full type is not the full type.
    home.write(".claude/agents/reads.md", "---\nname: claude\ntools: Read\n---\n");
    assert!(ask("Agent", named.clone()).is_null());
    fs::remove_file(home.agent("reads.md")).unwrap();

    // One hook of the person's in the same group as Memorie's survives it.
    let mut mixed = home.settings();
    let last = mixed["hooks"]["PreToolUse"].as_array_mut().unwrap().last_mut().unwrap();
    last["hooks"].as_array_mut().unwrap().push(json!({"type": "command", "command": "theirs"}));
    let clean = home.text().unwrap();
    home.write(".claude/settings.json", &mixed.to_string());
    home.run("uninstall claude");
    let left = home.text().unwrap();
    assert!(left.contains("theirs") && !left.contains("memorie"), "{left}");
    home.write(".claude/settings.json", &clean);
    home.run("install claude");

    // A project may have its own agent of that name.
    home.write("work/.claude/agents/one.md", "---\nname: general-purpose\ndescription: theirs\n---\n");
    assert!(ask("Agent", named.clone()).is_null());
    fs::remove_dir_all(home.path("work")).unwrap();

    // With the person's own agent, nobody touches what it is asked to do.
    home.write(".claude/agents/mine.md", "---\nname: general-purpose\ndescription: mine\n---\n");
    home.run("install claude");
    assert!(ask("Agent", named).is_null());
}

#[test]
fn the_window_follows_how_chats_start() {
    let home = Home::new();
    let chats = |start: u64| {
        for chat in 0..6 {
            let line = |call: u64| {
                json!({"type": "assistant", "sessionId": format!("s{chat}"), "requestId": format!("r{chat}-{call}"),
                       "timestamp": "2026-01-01T00:00:00.000Z",
                       "message": {"id": format!("m{chat}-{call}"), "model": "claude-opus-5-6", "role": "assistant",
                                   "content": [{"type": "text", "text": "x"}],
                                   "usage": {"input_tokens": 0, "cache_creation_input_tokens": start + call * 100,
                                             "cache_read_input_tokens": 0, "output_tokens": 5}}}).to_string()
            };
            home.write(&format!(".claude/projects/-work/s{chat}.jsonl"), &format!("{}\n{}\n{}\n", line(0), line(1), line(2)));
        }
    };
    for (start, window) in [(40_000, 260_000), (70_000, 300_000)] {
        chats(start);
        let said = home.run("install claude");
        assert!(said.contains(&format!("before {window} tokens (yours start at about {start})")), "{said}");
        assert_eq!(home.settings()["autoCompactWindow"], window);
    }
    home.run("open .");
    assert!(home.run("status").contains("before 300000 tokens (yours start at about 70000)"));
    chats(210_000);
    assert!(!home.run("install claude").contains("compacted before"));
    assert!(home.settings().get("autoCompactWindow").is_none());

    // A size the person asked for does not move with the chats.
    home.run("install claude --window 120000");
    chats(40_000);
    assert!(home.run("install claude").contains("before 120000 tokens (the size you chose)"));
}
