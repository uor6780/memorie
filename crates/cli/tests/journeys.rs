//! What a person goes through from nothing: install, work in several projects, move things around and leave.
//! The command, the MCP answers and the export must tell the same story as the files.
#![cfg(unix)]

use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

struct Person {
    _dir: tempfile::TempDir,
    home: PathBuf,
}

/// Node 22 through a pipe, as an agent reads it.
const NODE_TAP: &str = "\n> test\n> node --test\n\nTAP version 13\n# Subtest: adds\nnot ok 1 - adds\n  ---\n  \
duration_ms: 2.127375\n  type: 'test'\n  location: 'ROOT/src/cart.test.js:4:1'\n  failureType: 'testCodeFailure'\n  \
error: |-\n    Expected values to be strictly equal:\n    \n    1 !== 2\n    \n  code: 'ERR_ASSERTION'\n  \
name: 'AssertionError'\n  expected: 2\n  actual: 1\n  operator: 'strictEqual'\n  stack: |-\n    \
TestContext.<anonymous> (file://ROOT/src/cart.test.js:5:10)\n    \
Test.runInAsyncScope (node:async_hooks:214:14)\n  ...\n1..1\n# tests 1\n# suites 0\n# pass 0\n# fail 1\n";

/// The same failure for a person's terminal.
const NODE_SPEC: &str = "✖ adds (1.169083ms)\nℹ tests 1\nℹ pass 0\nℹ fail 1\n\n✖ failing tests:\n\n\
test at src/cart.test.js:4:1\n✖ adds (1.169083ms)\n  AssertionError [ERR_ASSERTION]: Expected values to be \
strictly equal:\n  \n  1 !== 2\n  \n      at TestContext.<anonymous> (file://ROOT/src/cart.test.js:5:10)\n      \
at Test.runInAsyncScope (node:async_hooks:214:14) {\n    code: 'ERR_ASSERTION'\n  }\n";

const NODE_PASS: &str = "TAP version 13\n# Subtest: adds\nok 1 - adds\n1..1\n# tests 1\n# pass 1\n# fail 0\n";

const PYTHON: &str = "Traceback (most recent call last):\n  File \"ROOT/app/store.py\", line 8, in <module>\n    \
boom()\n    ~~~~^^\n  File \"ROOT/app/store.py\", line 5, in boom\n    return {}['k']\n           ~~^^^^^\nKeyError: 'k'";

const RUST: &str = "   Compiling calc v0.1.0 (ROOT)\nerror[E0425]: cannot find value `q` in this scope\n --> \
src/main.rs:1:13\n  |\n1 | fn main() { q }\n  |             ^ not found in this scope\n\nerror: could not compile \
`calc` (bin \"calc\") due to 1 previous error";

impl Person {
    /// A home folder with three projects. A script stands in for Claude Code's own command.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        let person = Self { _dir: dir, home };
        let script = "#!/bin/sh\nif [ \"$2\" = remove ]; then echo '{}' > \"$HOME/.claude.json\"; else printf \
                      '{\"mcpServers\":{\"memorie\":{\"command\":\"%s\",\"args\":[\"mcp\"]}}}' \"$7\" > \"$HOME/.claude.json\"; fi\n";
        person.write("tools/claude", script);
        fs::set_permissions(person.home.join("tools/claude"), fs::Permissions::from_mode(0o755)).unwrap();
        for (path, text) in [
            ("shop/package.json", "{\"name\":\"shop\",\"type\":\"module\",\"scripts\":{\"test\":\"node --test\"}}\n"),
            ("shop/README.md", "# Shop\n\nSee [the design](docs/design.md).\n"),
            ("shop/docs/design.md", "# Design\n\nHow the money is kept.\n"),
            ("shop/src/cart.js", "export function sum(items) {\n  return items.reduce((a, b) => a + b.price, 0);\n}\n"),
            ("shop/src/checkout.js", "import { sum } from \"./cart.js\";\nexport const checkout = items => sum(items);\n"),
            ("shop/src/cart.test.js", "import { sum } from \"./cart.js\";\n"),
            ("tool/pyproject.toml", "[project]\nname = \"tool\"\nversion = \"0.1\"\n"),
            ("tool/app/__init__.py", ""),
            ("tool/app/store.py", "def load():\n    return {}\n"),
            ("calc/Cargo.toml", "[package]\nname = \"calc\"\nversion = \"0.1.0\"\n"),
            ("calc/src/main.rs", "fn main() { q }\n"),
        ] {
            person.write(path, text);
        }
        for project in ["shop", "tool", "calc"] {
            let made = Command::new("git").args(["init", "-q"]).current_dir(person.home.join(project)).status();
            assert!(made.unwrap().success());
        }
        person
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.home.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn try_run(&self, folder: &str, args: &[&str], input: &str) -> (bool, String) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_memorie"))
            .args(args)
            .current_dir(self.home.join(folder))
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", format!("{}:/usr/bin:/bin", self.home.join("tools").display()))
            .env("MEMORIE_HOME", self.home.join("data"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // A command that reads nothing may end first.
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        let output = child.wait_with_output().unwrap();
        let text = String::from_utf8(output.stdout).unwrap() + &String::from_utf8(output.stderr).unwrap();
        (output.status.success(), text)
    }

    fn run(&self, folder: &str, args: &[&str]) -> String {
        let (ok, text) = self.try_run(folder, args, "");
        assert!(ok, "{args:?}: {text}");
        text
    }

    fn export(&self, folder: &str) -> Value {
        serde_json::from_str(&self.run(folder, &["export"])).unwrap()
    }

    fn tool(&self, folder: &str, name: &str, arguments: Value) -> String {
        let messages = [
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "claude-code", "version": "2"}}}),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": name, "arguments": arguments}}),
        ];
        let input: String = messages.iter().map(|message| format!("{message}\n")).collect();
        let (ok, text) = self.try_run(folder, &["mcp"], &input);
        assert!(ok, "{text}");
        let answer: Value = text
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .find(|answer: &Value| answer["id"] == 2)
            .unwrap_or_else(|| panic!("no answer: {text}"));
        answer["result"]["content"][0]["text"].as_str().unwrap().to_owned()
    }

    /// One hook call with the fields Claude Code 2 sends.
    fn hook(&self, folder: &str, event: &str, fields: Value) -> String {
        let mut input = json!({
            "session_id": format!("chat-{folder}"),
            "transcript_path": self.home.join(".claude/projects/x/chat.jsonl"),
            "cwd": self.home.join(folder),
            "permission_mode": "default",
            "hook_event_name": event,
        });
        input.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        let (ok, text) = self.try_run(folder, &["hook", "claude"], &input.to_string());
        assert!(ok && serde_json::from_str::<Value>(&text).is_ok_and(|answer| answer.is_object()), "{event}: {text}");
        text
    }

    fn fails(&self, folder: &str, command: &str, output: &str) {
        let output = output.replace("ROOT", self.home.join(folder).to_str().unwrap());
        self.hook(folder, "PostToolUseFailure", json!({
            "tool_name": "Bash", "tool_input": {"command": command, "description": "Run it"}, "tool_use_id": "toolu_1",
            "error": format!("Exit code 1\n{output}"), "is_interrupt": false,
        }));
    }

    fn passes(&self, folder: &str, command: &str, output: &str) {
        self.hook(folder, "PostToolUse", json!({
            "tool_name": "Bash", "tool_input": {"command": command, "description": "Run it"}, "tool_use_id": "toolu_2",
            "tool_response": {"stdout": output, "stderr": "", "interrupted": false, "isImage": false},
        }));
    }

    /// Claude's Edit tool, with the change on disk between its two hooks.
    fn edit(&self, folder: &str, file: &str, from: &str, to: &str) {
        let path = self.home.join(folder).join(file);
        let before = fs::read_to_string(&path).unwrap();
        assert!(before.contains(from));
        let input = json!({"file_path": path, "old_string": from, "new_string": to, "replace_all": false});
        self.hook(folder, "PreToolUse", json!({"tool_name": "Edit", "tool_input": input, "tool_use_id": "toolu_3"}));
        fs::write(&path, before.replacen(from, to, 1)).unwrap();
        self.hook(folder, "PostToolUse", json!({
            "tool_name": "Edit", "tool_input": input, "tool_use_id": "toolu_3",
            "tool_response": {"filePath": path, "oldString": from, "newString": to, "originalFile": before,
                              "structuredPatch": [], "userModified": false, "replaceAll": false},
        }));
    }

    /// The files on disk, in the export and in the counts must be the same.
    fn agrees(&self, folder: &str, files: &[&str]) {
        self.run(folder, &["map"]);
        let export = self.export(folder);
        let known: Vec<&str> =
            export["files"].as_array().unwrap().iter().map(|file| file["path"].as_str().unwrap()).collect();
        assert_eq!(known, files);
        assert!(files.iter().all(|file| self.home.join(folder).join(file).is_file()));
        let current = |key: &str, wanted: &str| {
            export[key].as_array().unwrap().iter().filter(|item| item["status"] == wanted).count()
        };
        let stats = &export["stats"];
        assert_eq!(stats["files"], files.len());
        assert_eq!(stats["open_errors"], current("errors", "open"), "{export}");
        let status = self.run(folder, &["status"]);
        for line in [
            format!("files: {} ", files.len()),
            format!("notes: {} current, {} stale", stats["notes"], stats["stale_notes"]),
            format!("errors: {} open, {} closed", stats["open_errors"], stats["closed_errors"]),
        ] {
            assert!(status.contains(&line), "missing {line}:\n{status}");
        }
        // The first answer of a connection may start with what is needed to carry on.
        let answer = self.tool(folder, "memory_map", json!({}));
        let map = answer.rsplit("</memorie-carry-on>").next().unwrap();
        assert_eq!(self.run(folder, &["map"]).trim(), map.trim());
    }

    /// Everything Claude Code reads, apart from the projects and Memorie's own data.
    fn settings(&self) -> Vec<(PathBuf, String)> {
        let mut found = Vec::new();
        let mut folders = vec![self.home.join(".claude")];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).into_iter().flatten() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    found.push((path.clone(), fs::read_to_string(path).unwrap()));
                }
            }
        }
        found.sort();
        found
    }
}

fn has(text: &str, words: &[&str]) {
    for word in words {
        assert!(text.contains(word), "missing {word}:\n{text}");
    }
}

fn teach(person: &Person) {
    let saved = person.tool("shop", "memory_learn", json!({"batch": {
        "project": "A small shop",
        "folders": [{"path": "src", "purpose": "Shop code"}],
        "files": [{"path": "src/cart.js", "purpose": "Adds up prices"}, {"path": "docs/design.md", "purpose": "Money rules"}],
        "links": [{"from": "src/cart.js", "to": "docs/design.md", "kind": "documents", "why": "price rules"}],
        "flows": [{"name": "Checkout", "why": "to buy", "steps": [
            {"path": "src/checkout.js", "does": "starts"}, {"path": "src/cart.js", "does": "adds"}]}],
        "notes": [{"kind": "decision", "text": "Prices are integer cents", "files": ["src/cart.js"]}],
    }}));
    has(&saved, &["not saved 0"]);
}

const SHOP: &[&str] =
    &["README.md", "docs/design.md", "package.json", "src/cart.js", "src/cart.test.js", "src/checkout.js"];

#[test]
fn what_is_known_follows_files_that_are_edited_renamed_and_deleted() {
    let person = Person::new();
    person.run("", &["install", "claude"]);
    person.run("shop", &["open"]);
    person.hook("shop", "SessionStart", json!({"source": "startup"}));
    teach(&person);
    person.agrees("shop", SHOP);

    person.edit("shop", "src/cart.js", "a + b.price", "a + Math.round(b.price)");
    has(&person.run("shop", &["map", "src/cart.js"]), &["Adds up prices", "1 edits by agents", "src/checkout.js"]);

    fs::rename(person.home.join("shop/src/cart.js"), person.home.join("shop/src/basket.js")).unwrap();
    person.passes("shop", "git mv src/cart.js src/basket.js", "");
    let renamed = person.run("shop", &["map", "src/basket.js"]);
    has(&renamed, &["Adds up prices", "1 edits by agents", "docs/design.md", "Prices are integer cents", "Checkout"]);
    let (ok, old) = person.try_run("shop", &["map", "src/cart.js"], "");
    assert!(!ok && old.contains("closest: ") && old.contains("src/basket.js"), "{old}");
    has(&person.run("shop", &["notes"]), &["src/basket.js"]);

    let design = fs::read_to_string(person.home.join("shop/docs/design.md")).unwrap();
    fs::remove_dir_all(person.home.join("shop/docs")).unwrap();
    let left: &[&str] = &["README.md", "package.json", "src/basket.js", "src/cart.test.js", "src/checkout.js"];
    person.agrees("shop", left);
    assert!(!person.run("shop", &["map"]).contains("docs/"), "a deleted folder is still shown");
    has(&person.tool("shop", "memory_map", json!({"target": "docs/design.md"})), &["is not in the map"]);

    person.write("shop/docs/design.md", &design);
    has(&person.run("shop", &["map", "docs/design.md"]), &["Money rules", "src/basket.js"]);
}

#[test]
fn a_failure_of_each_language_opens_and_closes() {
    let person = Person::new();
    for (folder, command, failure, success, expected) in [
        ("shop", "npm test", NODE_TAP, NODE_PASS, ["strictly equal", "src/cart.test.js"]),
        ("shop", "node --test --test-reporter=spec", NODE_SPEC, "", ["strictly equal", "src/cart.test.js"]),
        ("tool", "python3 app/store.py", PYTHON, "", ["KeyError: 'k'", "app/store.py:5"]),
        ("calc", "cargo build", RUST, "    Finished `dev` profile in 0.1s", ["cannot find value `q`", "src/main.rs:1"]),
    ] {
        person.run(folder, &["open"]);
        person.fails(folder, command, failure);
        has(&person.run(folder, &["errors"]), &expected);
        has(&person.tool(folder, "memory_errors", json!({})), &expected);
        assert_eq!(person.export(folder)["stats"]["open_errors"], 1, "{command}");
        person.passes(folder, command, success);
        assert!(!person.run(folder, &["errors"]).contains(expected[0]), "{command} passed and its error is still open");
        has(&person.run(folder, &["errors", "--all"]), &["closed", expected[0]]);
    }
}

#[test]
fn an_error_belongs_to_the_project_where_the_command_ran() {
    let person = Person::new();
    for project in ["shop", "calc"] {
        person.run(project, &["open"]);
    }
    let command = format!("cd {} && cargo build", person.home.join("calc").display());
    person.fails("shop", &command, RUST);
    has(&person.run("calc", &["errors"]), &["cannot find value `q`", "src/main.rs:1"]);
    assert_eq!(person.export("shop")["stats"]["open_errors"], 0);
    // A later run from a chat in the project itself closes it.
    person.passes("calc", "cargo build", "    Finished `dev` profile in 0.1s");
    assert_eq!(person.export("calc")["stats"]["open_errors"], 0);
}

#[test]
fn a_moved_project_keeps_its_memory() {
    let person = Person::new();
    person.run("shop", &["open"]);
    teach(&person);
    fs::create_dir_all(person.home.join("old work")).unwrap();
    fs::rename(person.home.join("shop"), person.home.join("old work/tienda ñ")).unwrap();
    let moved = "old work/tienda ñ";
    person.run(moved, &["open"]);
    has(&person.run(moved, &["map"]), &["A small shop", "Adds up prices", "Prices are integer cents"]);
    person.agrees(moved, SHOP);
    let list: Value = serde_json::from_slice(&fs::read(person.home.join("data/registry.json")).unwrap()).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 1, "the old place is still listed: {list}");
}

#[test]
fn a_copied_project_starts_its_own_memory() {
    let person = Person::new();
    person.run("shop", &["open"]);
    teach(&person);
    let copied = Command::new("cp").arg("-R").args(["shop", "copy"]).current_dir(&person.home).status().unwrap();
    assert!(copied.success());
    person.run("copy", &["open"]);
    person.run("copy", &["note", "Only in the copy"]);
    has(&person.run("shop", &["map"]), &["A small shop", "Prices are integer cents"]);
    assert!(!person.run("shop", &["notes"]).contains("Only in the copy"));
}

#[test]
fn nothing_to_show_is_said() {
    let person = Person::new();
    person.run("shop", &["open"]);
    for args in [&["errors"][..], &["notes"], &["search", "qqqqqqq"]] {
        assert!(!person.run("shop", args).trim().is_empty(), "{args:?} prints nothing");
    }
}

#[test]
fn leaving_restores_claude_and_coming_back_finds_the_memory() {
    let person = Person::new();
    person.write(".claude/settings.json", "{\n  \"model\": \"opus\"\n}\n");
    person.write(".claude/skills/mine/SKILL.md", "---\nname: mine\n---\n");
    let before = person.settings();
    person.run("", &["install", "claude"]);
    assert_ne!(person.settings(), before);
    person.run("shop", &["open"]);
    person.run("shop", &["note", "Prices are integer cents", "--kind", "decision"]);
    has(&person.run("shop", &["status"]), &["claude: ready in every project"]);

    person.run("", &["uninstall", "claude"]);
    assert_eq!(person.settings(), before, "something of Memorie was left, or something of the person was lost");
    let status = person.run("shop", &["status"]);
    has(&status, &["notes: 1 current"]);
    let claude = status.lines().find(|line| line.trim_start().starts_with("claude: ")).unwrap();
    assert!(claude.ends_with("not connected"), "{claude}");

    person.run("", &["install", "claude"]);
    let start = person.hook("shop", "SessionStart", json!({"source": "startup"}));
    has(&start, &["Prices are integer cents"]);
}

/// Projects do not mix, also when their chats work at the same time.
#[test]
fn three_projects_stay_apart() {
    let person = Person::new();
    std::thread::scope(|scope| {
        for project in ["shop", "tool", "calc"] {
            let person = &person;
            scope.spawn(move || {
                person.run(project, &["open"]);
                person.hook(project, "SessionStart", json!({"source": "startup"}));
                person.run(project, &["note", &format!("Only about {project}")]);
            });
        }
    });
    for project in ["shop", "tool", "calc"] {
        let notes = person.run(project, &["notes"]);
        assert_eq!(notes.matches("Only about").count(), 1, "{notes}");
        has(&notes, &[&format!("Only about {project}")]);
        assert!(Path::new(person.export(project)["project"]["root"].as_str().unwrap()).ends_with(project));
    }
}
