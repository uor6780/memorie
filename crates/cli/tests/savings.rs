//! What `install claude` changes to spend less, in a home folder of its own.
#![cfg(unix)]

use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::Command,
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

    /// Adds a project of the person's.
    fn open(&self) {
        assert!(Command::new("git").args(["init", "-q"]).arg(self.path("work")).status().unwrap().success());
        self.run("open work");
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
        assert!(said.contains("To spend less: a light subagent that Claude can choose ('memorie-light'); subagents compacted near 200,000 tokens. '--no-savings'"), "{said}");
        let once = home.text();
        let now = home.settings();
        // How skills are listed is not Memorie's to change.
        let first: Value = serde_json::from_str(before.unwrap_or("{}")).unwrap();
        assert!(now.get("skillListingBudgetFraction").is_none());
        assert_eq!(now.get("skillOverrides"), first.get("skillOverrides"));
        assert!(!now.to_string().contains("hook launch"));
        assert!(now.get("autoCompactWindow").is_none(), "no chats to measure");
        assert!(now.get("agent").is_none());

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
    home.open();
    assert!(home.run("status --project work").contains("savings: off, as you chose"));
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
    for key in ["autoCompactWindow", "agent"] {
        assert!(left.as_object_mut().unwrap().shift_remove(key).is_some(), "{key}");
    }
    home.write(".claude/settings.json", &format!("{left:#}\n"));
    fs::remove_file(home.agent("general-purpose.md")).unwrap();
    fs::remove_file(home.agent("memorie-light.md")).unwrap();
    for _ in 0..3 {
        let said = home.run("install claude");
        assert!(said.contains("What you deleted of these stays out"), "{said}");
        let now = home.settings();
        assert!(["autoCompactWindow", "agent"].iter().all(|key| now.get(key).is_none()), "{now}");
        assert!(!home.agent("general-purpose.md").exists() && !home.agent("memorie-light.md").exists() && !home.agent("memorie-lean.md").exists());
    }
    home.run("install claude --savings --lean-main --window 150000");
    assert_eq!(home.settings(), whole);
    assert!(home.agent("general-purpose.md").exists() && home.agent("memorie-light.md").exists() && home.agent("memorie-full.md").exists());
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

    // Chosen elsewhere after the install: Memorie's own goes, also when it would write none now.
    home.write(".claude/settings.json", "{\n  \"a\": 1\n}\n");
    home.run("install claude --window 200000");
    let mut settings = home.settings();
    settings["env"] = json!({"CLAUDE_CODE_AUTO_COMPACT_WINDOW": "300k"});
    home.write(".claude/settings.json", &settings.to_string());
    let notes = fs::read_to_string(home.path("data/savings.json")).unwrap().replace("\"chosen\": true", "\"chosen\": false");
    home.write("data/savings.json", &notes);
    home.run("install claude");
    assert!(home.settings().get("autoCompactWindow").is_none());
    home.run("uninstall claude");

    // Changed after the install, so it is theirs.
    home.write(".claude/settings.json", "{\n  \"a\": 1\n}\n");
    home.run("install claude --window 200000");
    let changed = home.text().unwrap().replace("200000", "250000");
    home.write(".claude/settings.json", &changed);
    home.run("install claude");
    home.run("uninstall claude");
    assert_eq!(home.settings(), json!({"autoCompactWindow": 250_000, "a": 1}));
}

#[test]
fn agents_with_the_same_name_are_respected() {
    let home = Home::new();
    home.run("install claude");
    assert!(home.agent("general-purpose.md").exists());
    // The person's own arrives later, in any file: ours leaves, so that only one has the name.
    home.write(".claude/agents/team/any-file.md", "---\nname: general-purpose\ndescription: mine\n---\nMine.\n");
    let said = home.run("install claude");
    assert!(said.contains("your own agent 'general-purpose'") && !said.contains("subagents compacted"), "{said}");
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
    assert!(home.run("install claude").contains("subagents compacted") && home.agent("general-purpose.md").exists());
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
    home.open();
    let status = home.run("status --project work");
    assert!(status.contains("savings: a light subagent that Claude can choose ('memorie-light'); subagents compacted") && status.contains("main session without 2 connectors"), "{status}");

    // Needed once through the other agent: the next install gives it back to the main session.
    let call = json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": "mcp__files__list", "input": {}}]}});
    home.write(".claude/projects/-work/offer0/subagents/agent-a.jsonl", &format!("{call}\n"));
    home.write(".claude/projects/-work/offer0/subagents/agent-a.meta.json", "{\"agentType\":\"memorie-full\"}");
    home.run("install claude");
    assert!(main().contains("\ndisallowedTools: mcp__claude_ai_Google_Drive\n"), "{}", main());
    home.run("uninstall claude");
    assert!(home.run("status --project work").contains("savings: none"));
}

#[test]
fn what_every_chat_loads_is_read_where_claude_code_keeps_it() {
    let home = Home::new();
    let session = |name: &str| json!({"type": "assistant", "sessionId": name, "requestId": name, "timestamp": "2026-01-01T00:00:00.000Z",
        "message": {"id": name, "model": "claude-opus-5-6", "role": "assistant", "content": [{"type": "text", "text": "x"}],
                    "usage": {"input_tokens": 0, "cache_creation_input_tokens": 40_000, "cache_read_input_tokens": 0, "output_tokens": 5}}}).to_string();
    home.write(".claude/projects/-work/one.jsonl", &session("one"));
    for name in ["a", "b", "c"] {
        home.write(&format!("other/projects/-work/{name}.jsonl"), &session(name));
    }
    let look = |folder: Option<PathBuf>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_memorie"));
        command.arg("prefix").current_dir(home.path("")).env_clear().env("HOME", home.path("")).env("MEMORIE_HOME", home.path("data"));
        folder.map(|folder| command.env("CLAUDE_CONFIG_DIR", folder));
        String::from_utf8(command.output().unwrap().stdout).unwrap()
    };
    assert!(look(None).contains("Measured: 1 sessions"), "{}", look(None));
    assert!(look(Some(home.path("other"))).contains("Measured: 3 sessions"), "{}", look(Some(home.path("other"))));
}

#[test]
fn wrong_options_change_nothing() {
    let home = Home::new();
    for words in ["install codex --window 150000", "install claude --window 50000", "install claude --no-savings --window 150000", "install claude --no-savings --lean-main", "install claude --no-savings --savings"] {
        assert!(!home.try_run(words).0, "{words}");
        assert!(home.text().is_none() && !home.agent("").exists());
    }
}

/// The skills that 0.1.2 left with their name alone.
const NAMED: [&str; 19] = [
    "batch", "claude-approvals", "claude-in-chrome", "code-review", "debug", "deep-research", "design-sync",
    "doctor", "eval-builder", "fewer-permission-prompts", "loop", "plugin-authoring", "run",
    "run-skill-generator", "schedule", "simplify", "update-config", "verify", "workflow-authoring",
];

/// Leaves the account as 0.1.2 did after its install: `settings` with its hook for launches, its short
/// subagent and its notes, where `skills` are the overrides it wrote.
fn as_0_1_2(home: &Home, mut settings: Value, skills: &[&str], made: bool, more: Value) {
    home.run("install claude");
    let hooks = home.settings()["hooks"].clone();
    settings["hooks"] = hooks;
    let launch = json!({"matcher": "Agent|Task|Workflow", "hooks": [
        {"type": "command", "command": format!("{} hook launch", home.path(".memorie/bin/memorie").display()), "timeout": 5}]});
    settings["hooks"]["PreToolUse"].as_array_mut().unwrap().push(launch);
    home.write(".claude/settings.json", &format!("{settings:#}\n"));
    let agent = "---\nname: general-purpose\ndescription: short\ntools: Bash, Read\n---\nYour tool list is short on purpose.\n";
    home.write(".claude/agents/general-purpose.md", agent);
    home.write("data/agents.json", &json!({home.agent("general-purpose.md").to_str().unwrap(): agent}).to_string());
    let mut notes = json!({"keys": {"skillListingBudgetFraction": 0.0001}, "skills": {"made": made, "names": skills},
                           "chosen": false, "start": null, "hook": true, "unwanted": [], "main": false, "left out": 0, "since": 1_700_000_000});
    notes.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    home.write("data/savings.json", &json!({home.path(".claude/settings.json").to_str().unwrap(): notes}).to_string());
}

#[test]
fn an_update_gives_back_the_skills_and_the_tools() {
    let all: Value = NAMED.iter().map(|name| ((*name).to_owned(), Value::from("name-only"))).collect::<serde_json::Map<_, _>>().into();
    let but = |changes: Value| {
        let mut all = all.clone();
        all.as_object_mut().unwrap().extend(changes.as_object().unwrap().clone());
        all
    };
    let less = |name: &str| {
        let mut all = all.clone();
        all.as_object_mut().unwrap().shift_remove(name);
        all
    };
    let rest: Vec<_> = NAMED.into_iter().filter(|name| *name != "run").collect();
    for (settings, skills, made, more, left) in [
        // Untouched since: all of it goes.
        (json!({"skillListingBudgetFraction": 0.0001, "skillOverrides": all, "a": 1}), &NAMED[..], true, json!({}), json!({"a": 1})),
        // What the person had before, or changed after, stays: `run` was already so, and `loop` is off now.
        (json!({"skillListingBudgetFraction": 0.0001, "skillOverrides": but(json!({"mine": "off", "loop": "off"}))}), &rest[..], false, json!({}),
         json!({"skillOverrides": {"loop": "off", "run": "name-only", "mine": "off"}})),
        (json!({"skillListingBudgetFraction": 0.02, "skillOverrides": but(json!({"mine": "name-only"}))}), &NAMED[..], true, json!({}),
         json!({"skillListingBudgetFraction": 0.02, "skillOverrides": {"mine": "name-only"}})),
        // A limit in the environment does not keep Memorie's.
        (json!({"skillListingBudgetFraction": 0.0001, "skillOverrides": all, "env": {"SLASH_COMMAND_TOOL_CHAR_BUDGET": "9"}}), &NAMED[..], true, json!({}),
         json!({"env": {"SLASH_COMMAND_TOOL_CHAR_BUDGET": "9"}})),
        // Deleted by the person: nothing is said of it any more.
        (json!({"skillOverrides": less("loop")}), &NAMED[..], true, json!({"unwanted": ["hook launch", "skillOverrides.batch"]}), json!({})),
    ] {
        for word in ["install claude", "uninstall claude", "install claude --no-savings"] {
            let home = Home::new();
            as_0_1_2(&home, settings.clone(), skills, made, more.clone());
            let said = home.run(word);
            assert!(!said.contains("What you deleted"), "{said}");
            let mut now = home.text().map_or(json!({}), |_| home.settings());
            let hooks = now.as_object_mut().unwrap().shift_remove("hooks");
            assert_eq!(now, left, "{word}");
            assert!(!hooks.unwrap_or_default().to_string().contains("hook launch"), "{word}");
            if word == "install claude" {
                assert!(said.contains("Claude sees again what each skill is for"), "{said}");
                let agent = fs::read_to_string(home.agent("general-purpose.md")).unwrap();
                assert!(!agent.contains("\ntools:") && !agent.contains("isallowedTools") && !agent.contains("NEEDS_FULL_AGENT"), "{agent}");
                let once = home.text();
                assert!(!home.run(word).contains("Claude sees again"));
                assert_eq!(home.text(), once);
            } else {
                assert!(!home.agent("general-purpose.md").exists());
            }
        }
    }
}

#[test]
fn a_hook_of_the_person_next_to_the_old_one_stays() {
    let home = Home::new();
    as_0_1_2(&home, json!({}), &[], false, json!({}));
    let mut mixed = home.settings();
    let last = mixed["hooks"]["PreToolUse"].as_array_mut().unwrap().last_mut().unwrap();
    last["hooks"].as_array_mut().unwrap().push(json!({"type": "command", "command": "theirs"}));
    home.write(".claude/settings.json", &mixed.to_string());
    home.run("install claude");
    let text = home.text().unwrap();
    assert!(text.contains("theirs") && !text.contains("hook launch"), "{text}");
    home.run("uninstall claude");
    let left = home.text().unwrap();
    assert!(left.contains("theirs") && !left.contains("memorie"), "{left}");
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
    home.open();
    assert!(home.run("status --project work").contains("before 300000 tokens (yours start at about 70000)"));
    chats(210_000);
    assert!(!home.run("install claude").contains("compacted before"));
    assert!(home.settings().get("autoCompactWindow").is_none());

    // A size the person asked for does not move with the chats.
    home.run("install claude --window 120000");
    chats(40_000);
    assert!(home.run("install claude").contains("before 120000 tokens (the size you chose)"));
}
