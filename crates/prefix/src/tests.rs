use super::*;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

struct Home(tempfile::TempDir);

impl Home {
    fn write(&self, path: &str, text: &str) {
        let path = self.0.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fn settings(&self) -> Vec<u8> {
        fs::read(self.0.path().join(".claude/settings.json")).unwrap()
    }
    fn run(&self, more: &[&str]) -> Result<String> {
        let home = self.0.path().to_str().unwrap();
        let mut args = vec!["--home", home, "--project", home];
        args.extend(more);
        command(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }
}

const SETTINGS: &str = "{\n  \"model\": \"x\",\n  \"enabledPlugins\": {\n    \"idle@shop\": true,\n    \"busy@shop\": true,\n    \"hooked@shop\": true\n  },\n\t\"odd\"  : [1,2 ,{\"a\":\"}\\\"\"}]\n}";

fn skill(name: &str) -> String {
    format!("---\nname: {name}\ndescription: Does {name} things\n---\nBody\n")
}

/// `sessions` made-up sessions; the first one uses the busy plugin, a skill and a server.
fn home(sessions: usize) -> Home {
    let home = Home(tempfile::tempdir().unwrap());
    let root = home.0.path().to_owned();
    home.write(".claude/settings.json", SETTINGS);
    home.write(".claude/CLAUDE.md", "Rules\n@more.md\n");
    home.write(".claude/more.md", "More rules\n");
    let mut plugins = serde_json::Map::new();
    for name in ["idle", "busy", "hooked"] {
        let dir = format!(".claude/plugins/cache/shop/{name}");
        let manifest = json!({ "name": name }).to_string();
        home.write(&format!("{dir}/.claude-plugin/plugin.json"), &manifest);
        home.write(&format!("{dir}/skills/go/SKILL.md"), &skill("go"));
        plugins.insert(format!("{name}@shop"), json!([{ "installPath": root.join(&dir) }]));
    }
    home.write(".claude/plugins/cache/shop/hooked/hooks/hooks.json", "{}");
    let installed = json!({ "plugins": plugins }).to_string();
    home.write(".claude/plugins/installed_plugins.json", &installed);
    for name in ["lonely", "loved", "typed", "opened", "earlier"] {
        home.write(&format!(".claude/skills/{name}/SKILL.md"), &skill(name));
    }
    let state = json!({
        "mcpServers": { "quiet": {}, "loud": {}, "memorie": {} },
        "claudeAiMcpEverConnected": ["claude.ai Some App"],
        "skillUsage": { "earlier": { "usageCount": 2 } }
    });
    home.write(".claude.json", &state.to_string());
    for n in 0..sessions {
        home.write(&format!(".claude/projects/p/s{n}.jsonl"), &session(n));
    }
    home
}

fn session(n: usize) -> String {
    let names = [
        "lonely", "loved", "typed", "opened", "earlier", "packed", "idle:go", "busy:go",
        "hooked:go", "memorie",
    ];
    let listing: Vec<String> =
        names.iter().map(|s| format!("- {s}: Does {s} things\n  - and more")).collect();
    let servers = ["quiet", "loud", "memorie", "claude.ai Some App", "from-app"];
    let blocks: Vec<String> = servers.iter().map(|s| format!("## {s}\nUse it well.")).collect();
    let shape = json!({
        "system": [{ "type": "text", "text": "s".repeat(4000 + n * 40) }],
        "tools": [
            { "name": "Bash", "description": "b".repeat(400) },
            { "name": "mcp__quiet__look", "description": "q".repeat(800) },
            { "name": "mcp__from-app__make", "description": "a".repeat(800) },
            { "name": "Later", "description": "z".repeat(9000), "defer_loading": true }
        ]
    });
    let attach = |a: Value| json!({ "type": "attachment", "attachment": a });
    let mut content = vec![json!({ "type": "text", "text": "Hi" })];
    if n == 0 {
        let call = |name: &str, input: Value| {
            json!({ "type": "tool_use", "name": name, "input": input })
        };
        content.push(call("Skill", json!({ "skill": "busy:go" })));
        content.push(call("Skill", json!({ "skill": "loved" })));
        content.push(call("mcp__loud__shout", json!({})));
        content.push(call("Read", json!({ "file_path": "/x/skills/opened/SKILL.md" })));
    }
    let message = |id: String, content: Vec<Value>| {
        json!({ "type": "assistant", "message": {
            "id": id, "model": "m", "content": content,
            "usage": { "input_tokens": 10, "cache_read_input_tokens": 1500 + n * 10 }
        }})
    };
    let lines = [
        attach(json!({ "type": "skill_listing", "content": listing.join("\n"), "names": names })),
        attach(json!({ "type": "mcp_instructions_delta", "addedNames": servers, "addedBlocks": blocks })),
        json!({ "type": "api-request-shape", "shape": shape }),
        json!({ "type": "api-request-blob", "hash": "h", "message": { "role": "user", "content": "Hello" } }),
        json!({ "type": "api-request", "keep": 0, "tail": ["h"], "params": { "model": "m" } }),
        json!({ "type": "user", "message": { "content": "<command-name>/typed</command-name>" } }),
        message(format!("a{n}"), content.clone()),
        // The same message again, as transcripts repeat it, and a copy shared by every session.
        message(format!("a{n}"), content),
        message("shared".into(), vec![]),
    ];
    lines.iter().map(|l| format!("{l}\n")).collect()
}

fn planned(home: &Home) -> Vec<String> {
    let plan = home.run(&["--plan"]).unwrap();
    let mut lines: Vec<String> = plan
        .lines()
        .filter(|l| l.starts_with('+') && !l.starts_with("+++"))
        .map(|l| l[1..].trim().trim_end_matches(',').to_owned())
        .collect();
    lines.retain(|l| l.contains(": f") || l.contains("invocable") || l.contains("serverName") || l.contains("mcp__"));
    lines
}

#[test]
fn plans_only_what_was_never_used_and_can_be_known() {
    let home = home(6);
    let before = home.settings();
    let plan = planned(&home);
    let expected = [
        "\"lonely\": \"user-invocable-only\"",
        "\"packed\": \"user-invocable-only\"",
        "\"idle@shop\": false",
        "{ \"serverName\": \"claude.ai Some App\" }",
        "{ \"serverName\": \"quiet\" }",
        "\"mcp__from-app__*\"",
    ];
    for line in expected {
        assert!(plan.iter().any(|l| l == line), "{line} missing in {plan:#?}");
    }
    assert_eq!(plan.len(), expected.len(), "{plan:#?}");
    assert_eq!(home.settings(), before, "--plan must not write");
}

#[test]
fn too_few_sessions_prove_nothing() {
    let home = home(4);
    assert!(home.run(&["--plan"]).unwrap().starts_with("Nothing to turn off"));
    assert!(home.run(&["--apply"]).unwrap().starts_with("Nothing to turn off"));
    assert_eq!(home.settings(), SETTINGS.as_bytes());
}

#[test]
fn a_subagent_call_counts_as_use() {
    let home = home(6);
    let call = json!({ "type": "assistant", "message": { "id": "z", "model": "m",
        "usage": { "input_tokens": 5 }, "content": [
            { "type": "tool_use", "name": "mcp__quiet__look", "input": {} },
            { "type": "tool_use", "name": "Skill", "input": { "skill": "idle:go" } }] } });
    home.write(".claude/projects/p/s3/subagents/agent-1.jsonl", &call.to_string());
    let plan = planned(&home).join("\n");
    assert!(!plan.contains("quiet") && !plan.contains("idle"), "{plan}");
}

#[test]
fn applies_and_restores_byte_for_byte() {
    let home = home(6);
    let rules = fs::read(home.0.path().join(".claude/CLAUDE.md")).unwrap();
    home.run(&["--apply"]).unwrap();
    let after: Value = serde_json::from_slice(&home.settings()).unwrap();
    assert_eq!(after["enabledPlugins"]["idle@shop"], false);
    assert_eq!(after["enabledPlugins"]["busy@shop"], true);
    assert_eq!(after["odd"][2]["a"], "}\"");
    assert_eq!(after["skillOverrides"]["lonely"], "user-invocable-only");
    let once = home.settings();
    assert!(home.run(&["--apply"]).unwrap().starts_with("Nothing to turn off"));
    assert_eq!(home.settings(), once);
    home.run(&["--undo"]).unwrap();
    assert_eq!(home.settings(), SETTINGS.as_bytes());
    assert_eq!(fs::read(home.0.path().join(".claude/CLAUDE.md")).unwrap(), rules);
    assert!(home.run(&["--undo"]).is_err());
}

#[test]
fn undo_leaves_later_edits_alone() {
    let home = home(6);
    home.run(&["--apply"]).unwrap();
    let applied = String::from_utf8(home.settings()).unwrap();
    // Broken by hand: nothing is touched, and undo works once it is repaired.
    home.write(".claude/settings.json", "{\"mine\": 1");
    assert!(home.run(&["--undo"]).unwrap_err().to_string().contains("changed after"));
    // Something was added, and one of the choices was changed by the person.
    let edited = applied.replacen('{', "{\n  \"mine\": 1,", 1).replacen("\"lonely\": \"user-invocable-only\"", "\"lonely\": \"off\"", 1);
    assert!(edited.contains("\"off\""), "{applied}");
    home.write(".claude/settings.json", &edited);
    home.run(&["--undo"]).unwrap();
    let mut wanted: Value = serde_json::from_str(SETTINGS).unwrap();
    wanted["mine"] = 1.into();
    wanted["skillOverrides"] = json!({"lonely": "off"});
    assert_eq!(serde_json::from_slice::<Value>(&home.settings()).unwrap(), wanted);
    assert!(home.run(&["--undo"]).is_err());
    // And there is no dead end: the plan can be applied again.
    home.run(&["--apply"]).unwrap();
    // Everything ours is gone already.
    home.write(".claude/settings.json", "{\"mine\": 1}");
    home.run(&["--undo"]).unwrap();
    assert_eq!(home.settings(), b"{\"mine\": 1}");
}

#[test]
fn undo_after_another_edit_only_takes_its_own_text() {
    use crate::change::{Change, Store};
    for before in [
        "{}", "{\n  \"a\": 1\n}\n", "{\"permissions\":{\"deny\":[\"Bash(rm *)\"]},\"enabledPlugins\":{\"p@m\":true}}",
        "{\n  \"permissions\": {\n    \"allow\": [\"x\"]\n  },\n  \"skillOverrides\": {\"other\": \"off\"},\n  \"deniedMcpServers\": []\n}\n",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let store = Store { settings: dir.path().join("settings.json"), dir: dir.path().join("data") };
        fs::write(&store.settings, before).unwrap();
        let change = Change { plugins: vec!["p@m".into()], skills: vec!["s".into(), "t".into()], servers: vec!["one".into(), "two".into()], tools: vec!["x".into()] };
        store.apply(&change).unwrap();
        let applied = fs::read_to_string(&store.settings).unwrap();
        fs::write(&store.settings, applied.trim_end().strip_suffix('}').unwrap().trim_end().to_owned() + ",\n  \"late\": true\n}\n").unwrap();
        store.undo().unwrap();
        let text = fs::read_to_string(&store.settings).unwrap();
        let mut wanted: Value = serde_json::from_str(before).unwrap();
        wanted["late"] = true.into();
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), wanted, "{before} -> {text}");
        assert!(!store.dir.join("after.json").exists());
    }
}

#[test]
fn undo_removes_a_file_it_created() {
    let home = home(6);
    let path = home.0.path().join(".claude/settings.json");
    fs::remove_file(&path).unwrap();
    home.run(&["--apply"]).unwrap();
    assert!(path.exists());
    home.run(&["--undo"]).unwrap();
    assert!(!path.exists());
}

#[test]
fn broken_settings_are_never_overwritten() {
    let home = home(6);
    for text in ["{ not json", "{\"skillOverrides\": 3}"] {
        home.write(".claude/settings.json", text);
        assert!(home.run(&["--apply"]).is_err());
        assert_eq!(home.settings(), text.as_bytes());
    }
}

#[test]
fn reports_measured_and_estimated_apart() {
    let home = home(6);
    let text = home.run(&[]).unwrap();
    // Six replies of their own and one shared between copies.
    assert!(text.contains("Measured: 6 sessions, 7 model calls"), "{text}");
    assert!(text.contains("6 recorded requests"), "{text}");
    assert!(text.contains("| plugin hooked |") && text.contains("cannot be seen"), "{text}");
    assert!(text.contains("| MCP server from-app |") && text.contains("[\"mcp__from-app__*\"]"), "{text}");
}

#[test]
fn without_transcripts_it_reads_the_files_and_removes_nothing() {
    let home = home(0);
    let text = home.run(&[]).unwrap();
    assert!(text.contains("personal skill lonely") && text.contains("more.md"), "{text}");
    assert!(text.contains("Nothing can be turned off safely"), "{text}");
    let empty = Home(tempfile::tempdir().unwrap());
    empty.run(&[]).unwrap();
}

#[test]
fn edits_keep_every_other_byte() {
    let change = Change {
        plugins: vec!["a@b".into()],
        skills: vec!["s".into()],
        servers: vec!["claude.ai \"X\"".into()],
        tools: vec!["app".into()],
    };
    let cases = [
        "",
        "{}",
        "{ }\n",
        "{\"a\":1}",
        "{\"skillOverrides\":{\"t\":\"off\"},\"deniedMcpServers\":[]}",
        "{\"enabledPlugins\":{\"a@b\":true}}",
        "{\"permissions\":{\"allow\":[\"deny\"],\"deny\":[\"Bash(rm *)\"]}}",
        "{\r\n  \"deniedMcpServers\": [ {\"serverName\":\"y\"} ]\r\n}\r\n",
    ];
    for before in cases {
        // `edit` itself compares the result with the intended value.
        let after = change::edit(before, &change).unwrap_or_else(|e| panic!("{before}: {e}"));
        assert!(!change::diff(before, &after).is_empty());
    }
}

#[test]
fn rejects_bad_options() {
    let run = |args: &[&str]| command(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert!(run(&["--plan", "--apply"]).is_err());
    assert!(run(&["--sessions", "0"]).is_err());
    assert!(run(&["--what"]).is_err());
    assert!(run(&["--help"]).unwrap().contains("--undo"));
    assert!(!Path::new("prefix").exists());
}
