//! What repairs itself, and what the person's choices keep out, in home folders with spaces and accents.
#![cfg(unix)]

use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
};

const WELL: &str = "Nothing to repair.\n";
const SETTINGS: &str = ".claude/settings.json";
const SKILL: &str = ".claude/skills/memorie/SKILL.md";
const DESKTOP: &str = "Library/Application Support/Claude/claude_desktop_config.json";

struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Self {
        let home = Self(tempfile::Builder::new().prefix("L'été de José ").tempdir().unwrap());
        fs::create_dir_all(home.path(".claude")).unwrap();
        home.claude("tools/claude");
        home.program("tools/codex", "exit 0");
        home
    }

    fn program(&self, name: &str, script: &str) {
        self.write(name, &format!("#!/bin/sh\n{script}\n"));
        fs::set_permissions(self.path(name), fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Stands in for Claude Code's own command.
    fn claude(&self, name: &str) {
        self.program(name, "if [ \"$2\" = remove ]; then echo '{\"account\":1}' > \"$HOME/.claude.json\"; else printf \
             '{\"account\":1,\"mcpServers\":{\"memorie\":{\"command\":\"%s\",\"args\":[\"mcp\"]}}}' \"$7\" > \"$HOME/.claude.json\"; fi");
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().canonicalize().unwrap().join(name)
    }

    fn write(&self, name: &str, text: &str) {
        fs::create_dir_all(self.path(name).parent().unwrap()).unwrap();
        fs::write(self.path(name), text).unwrap();
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap()
    }

    fn json(&self, name: &str) -> Value {
        serde_json::from_str(&self.read(name)).unwrap()
    }

    fn change(&self, name: &str, change: impl FnOnce(&mut Value)) {
        let mut value = self.json(name);
        change(&mut value);
        self.write(name, &format!("{value:#}\n"));
    }

    fn run(&self, words: &str) -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_memorie"))
            .args(words.split(' '))
            .current_dir(self.0.path())
            .env_clear()
            .env("HOME", self.path(""))
            .env("PATH", format!("{}:/usr/bin:/bin", self.path("tools").display()))
            .env("MEMORIE_HOME", self.path(".memorie"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{words}: {output:?}");
        String::from_utf8(output.stdout).unwrap() + &String::from_utf8(output.stderr).unwrap()
    }

    fn repair(&self) -> String {
        self.run("install --repair")
    }

    /// Every file but Memorie's own notes.
    fn files(&self) -> BTreeMap<PathBuf, String> {
        fn walk(dir: &Path, all: &mut BTreeMap<PathBuf, String>) {
            for path in fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().path()) {
                if path.is_dir() {
                    walk(&path, all);
                } else if !path.to_string_lossy().contains(".memorie/") {
                    all.insert(path.clone(), fs::read_to_string(&path).unwrap());
                }
            }
        }
        let mut all = BTreeMap::new();
        walk(&self.path(""), &mut all);
        all
    }

    fn installed(agent: &str) -> Self {
        let home = Self::new();
        home.run(&format!("install {agent}"));
        assert_eq!(home.repair(), WELL);
        home
    }
}

#[test]
fn nothing_is_written_when_all_is_well_or_nothing_was_installed() {
    let home = Home::new();
    let before = home.files();
    assert_eq!(home.repair(), WELL);
    assert_eq!(home.run("update --auto"), "");
    assert_eq!(home.files(), before);
    assert!(!home.path(".memorie").exists());
    for agent in ["claude", "codex", "cursor", "goose", "opencode", "zed"] {
        home.run(&format!("install {agent}"));
    }
    let (before, record) = (home.files(), home.read(".memorie/installed.json"));
    let time = |name: &str| fs::metadata(home.path(name)).unwrap().modified().unwrap();
    let when = (time(SETTINGS), time(".memorie/installed.json"));
    assert_eq!(home.repair(), WELL);
    assert!(home.files() == before && home.read(".memorie/installed.json") == record);
    assert_eq!((time(SETTINGS), time(".memorie/installed.json")), when);
}

#[test]
fn what_is_lost_comes_back_every_time() {
    let home = Home::installed("claude");
    let before = home.files();
    for _ in 0..2 {
        home.change(SETTINGS, |settings| { settings.as_object_mut().unwrap().remove("hooks"); });
        home.write(".claude.json", "{\"account\":1}");
        fs::remove_dir_all(home.path(".claude/skills")).unwrap();
        // As the daily turn does it.
        assert_eq!(home.run("update --auto"), "");
        assert_eq!(home.files().keys().collect::<Vec<_>>(), before.keys().collect::<Vec<_>>());
        assert_eq!(home.json(SETTINGS)["hooks"].as_object().unwrap().len(), 8);
        // Only one of each.
        home.change(SETTINGS, |settings| { settings["hooks"].as_object_mut().unwrap().remove("Stop"); });
        fs::remove_dir_all(home.path(".claude/skills/memorie-share")).unwrap();
        assert_eq!(home.repair(), "Claude Code: put back skills, hooks. Its next chat uses it.\n");
        assert!(home.json(SETTINGS)["hooks"]["Stop"].is_array() && home.path(".claude/skills/memorie-share/SKILL.md").is_file());
        assert_eq!(home.repair(), WELL);
    }
}

#[test]
fn what_was_edited_and_a_deleted_subagent_stay() {
    let home = Home::installed("claude");
    home.write(SKILL, &(home.read(SKILL) + "\nMy own rule about memory_map.\n"));
    fs::remove_file(home.path(".claude/agents/memorie-light.md")).unwrap();
    home.change(SETTINGS, |settings| {
        let hooks = settings["hooks"].as_object_mut().unwrap();
        hooks["PreToolUse"][0]["matcher"] = "Write".into();
        hooks["PreCompact"][0]["hooks"][0]["timeout"] = 3.into();
    });
    let before = home.files();
    assert_eq!(home.repair(), WELL);
    // Also when a new version comes.
    home.change(".memorie/installed.json", |record| {
        for (_, agent) in record["agents"].as_object_mut().unwrap() {
            agent["version"] = "0.0.1".into();
        }
    });
    assert_eq!(home.repair(), WELL);
    assert_eq!(home.files(), before);
}

#[test]
fn an_earlier_version_is_brought_up_to_date() {
    let home = Home::installed("claude");
    let before = home.files();
    // One hook that the new version writes in another way, one it does not have, and one that is new.
    home.change(SETTINGS, |settings| {
        let hooks = settings["hooks"].as_object_mut().unwrap();
        hooks["PostToolUse"][0]["matcher"] = "Bash".into();
        let stop = hooks["Stop"].clone();
        hooks.insert("SubagentStop".into(), stop);
        hooks.remove("PreCompact");
    });
    let hooks = home.json(SETTINGS)["hooks"].clone();
    home.change(".memorie/installed.json", |record| {
        for (_, agent) in record["agents"].as_object_mut().unwrap().iter_mut().filter(|(_, agent)| agent["agent"] == "claude") {
            agent["version"] = "0.0.1".into();
            agent["hooks"] = hooks.as_object().unwrap().iter().map(|(event, groups)| (event.clone(), groups[0].clone())).collect::<serde_json::Map<_, _>>().into();
        }
    });
    assert_eq!(home.repair(), "Claude Code: updated hooks. Its next chat uses it.\n");
    let now: Value = home.json(SETTINGS)["hooks"].clone();
    assert_eq!(now, serde_json::from_str::<Value>(&before[&home.path(SETTINGS)]).unwrap()["hooks"]);
    // With no record, as after 0.1.6, what is there counts as Memorie's.
    fs::remove_file(home.path(".memorie/installed.json")).unwrap();
    home.write(SKILL, &(home.read(SKILL) + "\nfrom an earlier version\n"));
    fs::remove_dir_all(home.path(".claude/skills/memorie-map")).unwrap();
    assert!(home.repair().contains("Claude Code: put back skills"));
    assert_eq!(home.read(SKILL), before[&home.path(SKILL)]);
    assert!(home.path(".claude/skills/memorie-map/SKILL.md").is_file());
    // A newer version's work is not taken back.
    home.change(".memorie/installed.json", |record| {
        for (_, agent) in record["agents"].as_object_mut().unwrap() {
            agent["version"] = "99.0.0".into();
        }
    });
    fs::remove_dir_all(home.path(".claude/skills")).unwrap();
    assert_eq!(home.repair(), WELL);
}

#[test]
fn a_server_written_by_hand_stays_alone() {
    let home = Home::new();
    let launcher = home.path(".memorie/bin/memorie");
    fs::create_dir_all(launcher.parent().unwrap()).unwrap();
    symlink(env!("CARGO_BIN_EXE_memorie"), &launcher).unwrap();
    home.write(".cursor/mcp.json", &json!({"mcpServers": {"memorie": {"command": launcher, "args": ["mcp"]}}}).to_string());
    let before = home.files();
    assert_eq!(home.repair(), WELL);
    assert_eq!(home.files(), before);
}

#[test]
fn a_reset_brings_everything_back_each_time() {
    let home = Home::installed("claude");
    let before = home.files();
    for _ in 0..2 {
        fs::remove_dir_all(home.path(".claude")).unwrap();
        fs::remove_file(home.path(".claude.json")).unwrap();
        let said = home.repair();
        assert!(said.contains("put back MCP server, skills, hooks, subagents"), "{said}");
        assert_eq!(home.files(), before);
        assert_eq!(home.repair(), WELL);
    }
    // Written halfway.
    for name in [SKILL, ".claude/agents/general-purpose.md"] {
        home.write(name, "");
    }
    assert!(home.repair().contains("put back skills, subagents"));
    assert_eq!(home.files(), before);
}

#[test]
fn a_broken_command_works_again() {
    let home = Home::installed("claude");
    let launcher = home.path(".memorie/bin/memorie");
    fs::remove_file(&launcher).unwrap();
    symlink("/nowhere/memorie", &launcher).unwrap();
    assert!(home.repair().contains("works again"));
    assert!(Command::new(&launcher).arg("--version").status().unwrap().success());
    // Settings that name a program that is gone, next to a hook of the person's.
    let text = home.read(SETTINGS).replace(".memorie/bin/memorie", "gone/memorie");
    home.write(SETTINGS, &text);
    home.change(SETTINGS, |settings| {
        settings["hooks"]["Stop"][0]["hooks"].as_array_mut().unwrap().push(json!({"type": "command", "command": "mine"}));
    });
    let text = home.read(".claude.json").replace(".memorie/bin/memorie", "gone/memorie");
    home.write(".claude.json", &text);
    let said = home.repair();
    assert!(said.contains("put back MCP server, hooks"), "{said}");
    let settings = home.read(SETTINGS);
    assert!(!settings.contains("gone/memorie") && settings.contains("\"mine\"") && !home.read(".claude.json").contains("gone"));
    assert_eq!(home.repair(), WELL);
}

#[test]
fn settings_that_cannot_be_read_stay_and_the_rest_is_repaired() {
    let home = Home::installed("claude");
    home.run("install codex");
    for (name, text) in [(SETTINGS, "{broken"), (".claude.json", "{\"a\": "), (".codex/config.toml", "a = = 1"), (".codex/hooks.json", "[]")] {
        home.write(name, text);
    }
    fs::remove_dir_all(home.path(".claude/skills")).unwrap();
    fs::remove_dir_all(home.path(".agents")).unwrap();
    let said = home.repair();
    assert!(said.contains("Claude Code: put back skills") && said.contains("Codex: put back skills"), "{said}");
    fs::create_dir_all(home.path("shop/.git")).unwrap();
    home.run("open shop");
    let status = home.run("status --project shop");
    for text in [&said, &status] {
        for name in ["settings.json", ".claude.json", "config.toml", "hooks.json"] {
            assert_eq!(text.matches(name).count(), 1, "{name}: {text}");
        }
    }
    assert_eq!(home.read(SETTINGS), "{broken");
    assert_eq!(home.read(".claude.json"), "{\"a\": ");
    assert_eq!(home.read(".codex/config.toml"), "a = = 1");
    assert_eq!(home.read(".codex/hooks.json"), "[]");
}

#[test]
fn uninstall_stays() {
    let home = Home::installed("claude");
    home.run("install codex");
    let codex = home.path(".codex/config.toml");
    home.run("uninstall claude");
    assert_eq!(home.repair(), WELL);
    assert!(!home.path(SKILL).exists() && !home.path(DESKTOP).exists() && codex.is_file());
    // Its own command is missing, so its server is still there, and even so nothing comes back.
    home.run("install claude");
    fs::remove_file(home.path("tools/claude")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_memorie")).args(["uninstall", "claude"]).env_clear()
        .env("HOME", home.path("")).env("PATH", "/usr/bin:/bin").env("MEMORIE_HOME", home.path(".memorie")).output().unwrap();
    // A computer that has Claude Code in a usual place still finds it.
    if !output.status.success() {
        assert!(home.read(".claude.json").contains("memorie"));
    }
    assert_eq!(home.repair(), WELL);
    assert!(!home.path(SKILL).exists());
}

#[test]
fn savings_that_are_off_stay_off() {
    let home = Home::installed("claude");
    home.run("install claude --no-savings");
    fs::remove_dir_all(home.path(".claude")).unwrap();
    assert!(home.repair().contains("hooks"));
    assert!(!home.path(".claude/agents").exists());
}

/// Claude Desktop is found in the home folder's Applications, and its Claude Code inside its data.
#[cfg(target_os = "macos")]
#[test]
fn one_install_sets_up_claude_code_and_claude_desktop() {
    for id in ["claude", "claude-desktop"] {
        let home = Home::new();
        fs::remove_file(home.path("tools/claude")).unwrap();
        fs::create_dir_all(home.path("Applications/Claude.app")).unwrap();
        home.claude("Library/Application Support/Claude/claude-code/2.1.10/abc/claude.app/Contents/MacOS/claude");
        home.program("Library/Application Support/Claude/claude-code/2.1.9/claude.app/Contents/MacOS/claude", "exit 1");
        home.write(DESKTOP, "{\"preferences\":{\"a\":true}}");
        let before = home.files();
        let said = home.run(&format!("install {id}"));
        assert!(said.contains("Claude Code is ready: MCP server, skills, hooks.") && said.contains("Claude Desktop chats is ready: MCP server."), "{said}");
        assert!(said.contains("Nobody has to ask for it") && said.contains("MEMORIE.md"));
        assert_eq!(home.repair(), WELL);
        let said = home.run(&format!("uninstall {id}"));
        assert!(said.contains("Claude Code") && said.contains("Claude Desktop chats"), "{said}");
        let mut after = home.files();
        after.remove(&home.path(".claude.json"));
        assert_eq!(after, before);
        // Taken out by its name, it stays out when the other is installed.
        home.run("install claude");
        home.run("uninstall claude-desktop");
        home.run("install claude");
        assert_eq!(home.read(DESKTOP), "{\"preferences\":{\"a\":true}}");
        assert!(home.path(SKILL).exists());
    }
}

#[test]
fn the_new_commands_answer_and_the_silent_one_never_fails() {
    let home = Home::new();
    for words in ["keeper --auto", "keeper --auto --project", "keeper --auto --project /nowhere/x", "keeper --auto --wrong"] {
        assert_eq!(home.run(words), "", "{words}");
    }
    assert!(!home.path(".memorie").exists());
    for words in ["keeper --off", "keeper --on", "page --off", "page --on"] {
        assert!(!home.run(words).is_empty(), "{words}");
    }
    assert!(home.run("help page").contains("--no") && home.run("help install").contains("--repair"));
}
