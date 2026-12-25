//! Every hook through the real program, in the orders that happen in practice and in some that should not.

use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
};

struct World {
    dir: tempfile::TempDir,
    project: PathBuf,
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = fs::canonicalize(dir.path()).unwrap().join("work");
        fs::create_dir_all(project.join(".git")).unwrap();
        fs::create_dir_all(project.join("src")).unwrap();
        fs::write(project.join("src/cart.py"), "def total():\n    return 1\n").unwrap();
        fs::write(project.join("CHANGELOG.md"), "# Changes\n\n- 7: carts have a total\n").unwrap();
        Self { dir, project }
    }

    fn send(&self, input: &str) -> String {
        self.send_to("claude", input)
    }

    fn send_to(&self, name: &str, input: &str) -> String {
        let mut child = Command::new(env!("CARGO_BIN_EXE_memorie"))
            .args(["hook", name])
            .current_dir(&self.project)
            .env("MEMORIE_HOME", self.dir.path().join("data"))
            .env("HOME", fs::canonicalize(self.dir.path()).unwrap())
            .env_remove("CLAUDE_PROJECT_DIR")
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("MEMORIE_KEEPER")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        let done = child.wait_with_output().unwrap();
        assert!(done.status.success(), "a hook must not fail: {input}");
        String::from_utf8(done.stdout).unwrap().trim().to_owned()
    }

    fn hook(&self, session: &str, event: &str, fields: Value) -> String {
        let mut input = json!({"session_id": session, "cwd": self.project, "hook_event_name": event,
                               "transcript_path": self.dir.path().join(format!("{session}.jsonl"))});
        input.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        self.send(&input.to_string())
    }

    fn subagent(&self, session: &str, id: &str, kind: &str) -> String {
        said(&self.hook(session, "SubagentStart", json!({"agent_id": id, "agent_type": kind})))
    }

    fn index(&self) {
        self.run(&["open", self.project.to_str().unwrap()]);
    }

    fn run(&self, args: &[&str]) {
        // Stands in for Claude Code's command, which not every computer has.
        let tools = self.dir.path().join("tools");
        fs::create_dir_all(&tools).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::write(tools.join("claude"), "#!/bin/sh\n").unwrap();
            fs::set_permissions(tools.join("claude"), fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = std::env::var("PATH").unwrap_or_default();
        let done = Command::new(env!("CARGO_BIN_EXE_memorie"))
            .args(args)
            .env("PATH", format!("{}:{path}", tools.display()))
            .current_dir(&self.project)
            .env("MEMORIE_HOME", self.dir.path().join("data"))
            .env("HOME", fs::canonicalize(self.dir.path()).unwrap())
            .env_remove("CLAUDE_CONFIG_DIR")
            .output()
            .unwrap();
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    }
}

fn said(answer: &str) -> String {
    let answer: Value = serde_json::from_str(answer).unwrap_or_else(|_| panic!("not JSON: {answer}"));
    answer["hookSpecificOutput"]["additionalContext"].as_str().unwrap_or_default().to_owned()
}

/// Every event a session sends, with the fields Claude Code gives.
fn every_event(world: &World) -> Vec<(&'static str, Value)> {
    let file = world.project.join("src/cart.py");
    let edit = json!({"file_path": file, "old_string": "1", "new_string": "2"});
    vec![
        ("SubagentStart", json!({"agent_id": "a1", "agent_type": "general-purpose"})),
        ("SessionStart", json!({"source": "startup"})),
        ("SessionStart", json!({"source": "resume"})),
        ("SessionStart", json!({"source": "clear"})),
        ("SessionStart", json!({"source": "compact"})),
        ("SessionStart", json!({"source": "fork"})),
        ("UserPromptSubmit", json!({"prompt": "Fix the cart"})),
        ("PreToolUse", json!({"tool_name": "Edit", "tool_input": edit})),
        ("PostToolUse", json!({"tool_name": "Edit", "tool_input": edit, "tool_response": {}})),
        ("PostToolUse", json!({"tool_name": "Bash", "tool_input": {"command": "ls"},
                               "tool_response": {"stdout": "a", "stderr": "", "interrupted": false}})),
        ("PostToolUseFailure", json!({"tool_name": "Bash", "tool_input": {"command": "false"}, "error": "Exit code 1"})),
        ("PostToolUse", json!({"tool_name": "mcp__memorie__memory_note", "tool_response": {},
                               "tool_input": {"kind": "session", "text": "Goal: a cart that adds up"}})),
        ("PreCompact", json!({"trigger": "auto"})),
        ("Stop", json!({"last_assistant_message": "Done", "stop_hook_active": false})),
    ]
}

/// What a hook may print: JSON, or for `PreCompact` plain text or nothing.
fn check(event: &str, answer: &str) {
    if event == "PreCompact" {
        assert!(!answer.starts_with('{'), "{answer}");
    } else {
        assert!(serde_json::from_str::<Value>(answer).is_ok_and(|answer| answer.is_object()), "{event}: {answer}");
    }
}

#[test]
fn any_event_may_come_first() {
    let world = World::new();
    for (at, (event, fields)) in every_event(&world).into_iter().enumerate() {
        // A project of its own, so that nothing is known yet.
        let fresh = World::new();
        check(event, &fresh.hook("s1", event, fields.clone()));
        // The same in a known project, for a chat never seen before, and once more.
        world.index();
        for _ in 0..2 {
            check(event, &world.hook(&format!("new{at}"), event, fields.clone()));
        }
    }
}

#[test]
fn any_event_may_follow_any_other() {
    let world = World::new();
    world.index();
    let events = every_event(&world);
    for (first, fields) in &events {
        for (second, more) in &events {
            let session = format!("{first}{}{second}{}", fields["source"], more["source"]);
            check(first, &world.hook(&session, first, fields.clone()));
            check(second, &world.hook(&session, second, more.clone()));
        }
    }
}

#[test]
fn a_subagent_may_start_before_its_chat() {
    let world = World::new();
    world.index();
    let first = world.subagent("s1", "a1", "general-purpose");
    assert!(first.contains("src/: cart.py") && first.contains("- 7: carts have a total"), "{first}");
    world.hook("s1", "SessionStart", json!({"source": "startup"}));
    for source in ["compact", "clear"] {
        world.hook("s1", "SessionStart", json!({"source": source}));
        assert_eq!(world.subagent("s1", "a2", "general-purpose"), first, "the prompt cache is lost after {source}");
    }
    for kind in ["Explore", "Plan", "my-plugin:reviewer", "", "GENERAL-PURPOSE", "../x", "</memorie>"] {
        assert_eq!(world.subagent("s1", "a3", kind), "", "{kind}");
    }
}

#[test]
fn a_project_not_read_yet_still_gives_the_advice() {
    let world = World::new();
    let text = world.subagent("s1", "a1", "general-purpose");
    assert!(text.contains("The task comes first"), "{text}");
}

#[test]
fn chats_at_the_same_time_do_not_mix_or_block() {
    let world = World::new();
    world.index();
    thread::scope(|scope| {
        for number in 0..6 {
            let world = &world;
            scope.spawn(move || {
                let session = format!("s{number}");
                world.hook(&session, "UserPromptSubmit", json!({"prompt": format!("Only for chat {number}: secretword{number}")}));
                let texts: Vec<String> = thread::scope(|scope| {
                    let started: Vec<_> = (0..3)
                        .map(|id| {
                            let session = &session;
                            scope.spawn(move || world.subagent(session, &format!("a{id}"), "general-purpose"))
                        })
                        .collect();
                    started.into_iter().map(|one| one.join().unwrap()).collect()
                });
                for text in &texts {
                    assert!(text.contains("The task comes first"), "{text}");
                    assert!(!text.contains("secretword"), "{text}");
                }
                world.hook(&session, "PreCompact", json!({"trigger": "auto"}));
                let back = said(&world.hook(&session, "SessionStart", json!({"source": "compact"})));
                for other in (0..6).filter(|other| *other != number) {
                    assert!(!back.contains(&format!("secretword{other}")), "{back}");
                }
            });
        }
    });
}

#[test]
fn broken_input_is_harmless() {
    let world = World::new();
    world.index();
    for input in ["", "{", "[]", "null", "{}", "\"text\"", r#"{"hook_event_name":"SubagentStart"}"#] {
        assert_eq!(world.send(input), "{}", "{input}");
    }
    for (event, _) in every_event(&world) {
        for fields in [json!({}), json!({"agent_type": 7, "source": [], "tool_name": {}, "tool_input": "x", "prompt": null})] {
            check(event, &world.hook("s1", event, fields.clone()));
            let mut without_chat = fields;
            without_chat["session_id"] = "".into();
            check(event, &world.hook("s1", event, without_chat));
        }
    }
    assert_eq!(world.hook("s1", "SomethingNew", json!({})), "{}");
}

#[test]
fn a_folder_that_is_no_project_is_left_alone() {
    let world = World::new();
    let plain = world.dir.path().join("notes");
    fs::create_dir(&plain).unwrap();
    for (event, fields) in every_event(&world) {
        for folder in [plain.clone(), world.dir.path().join("gone"), PathBuf::from("/")] {
            let mut fields = fields.clone();
            fields["cwd"] = folder.to_str().unwrap().into();
            let answer = world.hook("s1", event, fields.clone());
            check(event, &answer);
            if event != "PreCompact" {
                assert_eq!(answer, "{}", "{event} in {}", folder.display());
            }
        }
    }
    assert!(!world.dir.path().join("data").exists());
}

#[test]
fn a_damaged_memory_is_harmless() {
    let world = World::new();
    world.index();
    let projects = world.dir.path().join("data/projects");
    for folder in fs::read_dir(&projects).unwrap() {
        for file in fs::read_dir(folder.unwrap().path()).unwrap() {
            fs::write(file.unwrap().path(), "not a database").unwrap();
        }
    }
    for (event, fields) in every_event(&world) {
        check(event, &world.hook("s1", event, fields));
    }
}

/// The hook that chooses the type of a new agent, in a home with Memorie installed and in one without.
#[test]
fn launches_are_answered_with_and_without_a_project() {
    let world = World::new();
    let calls = [
        ("Workflow", json!({"script": "export const meta = {}\nreturn await agent('look')"}), true),
        ("Workflow", json!({"script": "export const meta = {}\nreturn await agent('look')", "resumeFromRunId": "r1"}), false),
        ("Workflow", json!({"script": "const a = `never closed"}), false),
        ("Workflow", json!({"name": "saved"}), false),
        ("Agent", json!({"prompt": "Use mcp__other__thing", "subagent_type": "general-purpose"}), true),
        ("Agent", json!({"prompt": "Fix the cart", "subagent_type": "general-purpose"}), false),
        ("Agent", json!({"prompt": "Use mcp__other__thing", "subagent_type": "Explore"}), false),
        ("Edit", json!({"file_path": "a"}), false),
    ];
    let types = json!({"type": "attachment", "attachment": {"type": "agent_listing_delta", "addedTypes": ["claude"]}});
    let chat = world.project.with_file_name("chat.jsonl");
    fs::write(&chat, format!("{types}\n")).unwrap();
    for is_installed in [false, true] {
        if is_installed {
            world.run(&["install", "claude"]);
        }
        for (tool, call, changes) in &calls {
            for folder in [world.project.clone(), world.project.with_file_name("gone")] {
                let input = json!({"session_id": "s1", "cwd": folder, "hook_event_name": "PreToolUse",
                                   "transcript_path": chat, "tool_name": tool, "tool_input": call});
                let answer: Value = serde_json::from_str(&world.send_to("launch", &input.to_string())).unwrap();
                let new = &answer["hookSpecificOutput"];
                assert_eq!(new["updatedInput"].is_object(), *changes && is_installed, "{tool} {call}: {answer}");
                assert!(new["permissionDecision"].is_null(), "the person still approves the call");
                // What the call had besides the change is still there.
                if new["updatedInput"].is_object() {
                    for key in call.as_object().unwrap().keys() {
                        assert!(!new["updatedInput"][key].is_null(), "{key}");
                    }
                }
            }
        }
        for input in ["", "[]", "null", "{}", r#"{"tool_name":7}"#, r#"{"tool_name":"Workflow","tool_input":{"script":9}}"#] {
            assert_eq!(world.send_to("launch", input), "{}", "{input}");
        }
    }
    // Both hooks and the subagent's own start, one after another as Claude Code calls them.
    world.index();
    world.hook("s1", "SessionStart", json!({"source": "startup"}));
    assert!(world.subagent("s1", "a1", "general-purpose").contains("src/: cart.py"));
}

#[test]
fn a_note_comes_back_and_a_chat_without_one_still_finds_its_work() {
    let world = World::new();
    world.index();
    let compact = |session: &str| {
        let told = world.hook(session, "PreCompact", json!({"trigger": "auto"}));
        (told, said(&world.hook(session, "SessionStart", json!({"source": "compact"}))))
    };
    let note = |session: &str, more: Value| {
        let mut fields = json!({"tool_name": "mcp__memorie__memory_note", "tool_response": {},
                                "tool_input": {"kind": "session", "text": "Rule: never touch the tax table"}});
        fields.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        world.hook(session, "PostToolUse", fields)
    };
    // Without a note the summary holds the rules itself, and one line says where the rest is.
    world.hook("s1", "UserPromptSubmit", json!({"prompt": "Never touch the tax table"}));
    let (told, back) = compact("s1");
    assert!(told.contains("every rule and every decision") && !told.contains("tax table"), "{told}");
    assert!(back.contains("memorie show ") && !back.contains('\n'), "{back}");
    // What a subagent notes is not the chat's.
    assert_eq!(note("s1", json!({"agent_id": "a1"})), "{}");
    assert!(!compact("s1").0.contains("tax table"));

    assert_eq!(note("s1", json!({})), "{}");
    for _ in 0..2 {
        let (told, back) = compact("s1");
        assert!(told.contains("Rule: never touch the tax table") && told.len() < 10_000, "{told}");
        assert!(back.contains("Rule: never touch the tax table") && !back.contains("memorie show "), "{back}");
    }
    let inside = json!({"agent_id": "a1", "source": "compact"});
    assert_eq!(world.hook("s1", "SessionStart", inside), "{}", "a subagent gets nothing of the chat");
    assert_eq!(world.hook("s1", "PreCompact", json!({"agent_id": "a1"})), "");
    // Another chat at the same time knows nothing of it, and a new one is only told where it is.
    assert!(!compact("s2").0.contains("tax table"));
    let cleared = said(&world.hook("s3", "SessionStart", json!({"source": "clear"})));
    assert!(cleared.contains("memory_open event:") && !cleared.contains("tax table"), "{cleared}");
}

#[test]
fn a_request_already_done_is_answered_with_its_files() {
    let world = World::new();
    world.index();
    let ask = |session: &str, prompt: &str| said(&world.hook(session, "UserPromptSubmit", json!({"prompt": prompt})));
    ask("old", "add a discount coupon to the checkout basket");
    let path = world.project.join("src/cart.py");
    fs::write(&path, "def total():\n    return 2\n").unwrap();
    let edit = json!({"file_path": path, "old_string": "return 1", "new_string": "return 2"});
    world.hook("old", "PostToolUse", json!({"tool_name": "Edit", "tool_input": edit, "tool_response": {}}));
    world.hook("old", "Stop", json!({"last_assistant_message": "The coupon works.", "stop_hook_active": false}));
    let told = ask("new", "add a discount coupon to the basket");
    assert!(told.contains("Done in an earlier chat") && told.contains("src/cart.py [event:"), "{told}");
    assert_eq!(ask("new", "add a discount coupon to the basket"), "", "once in a chat");
    assert_eq!(ask("other", "add a login page"), "");
}

#[test]
fn a_shared_map_is_mentioned_once_in_a_chat() {
    let world = World::new();
    let start = |session: &str, more: Value| {
        let mut fields = json!({"source": "startup"});
        fields.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        said(&world.hook(session, "SessionStart", fields))
    };
    assert_eq!(start("a", json!({})), "", "nothing is shared");
    fs::write(world.project.join("MEMORIE.md"), "<!-- memorie:shared-map v1 -->\n# Shared project map\n").unwrap();
    assert_eq!(start("sub", json!({"agent_id": "x"})), "");
    assert_eq!(start("b", json!({"source": "resume"})), "");
    assert!(start("b", json!({})).contains("memorie share --get"));
    assert_eq!(start("b", json!({})), "", "once in a chat");
    assert!(start("b", json!({"source": "clear"})).contains("memorie share --get"), "it was cleared");
}
