//! `memorie install` in a home folder of its own, with a stand-in for Claude Code's command.
#![cfg(unix)]

use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::{Command, Output},
};

const EDITS: &[(&str, &str, &str)] = &[
    ("codex", ".codex/config.toml", "model = \"m\"\n\n[mcp_servers.other]\ncommand = \"x\"\n"),
    ("cursor", ".cursor/mcp.json", "{\n  \"mcpServers\": {\n    \"other\": {\"command\": \"x\"}\n  }\n}\n"),
    ("copilot-cli", ".copilot/mcp-config.json", "{\"mcpServers\": {\"other\": {\"command\": \"x\"}}}"),
    ("gemini", ".gemini/settings.json", "{\n  // mine\n  \"theme\": \"x\",\n}\n"),
    ("opencode", ".config/opencode/opencode.jsonc", "{\n  \"model\": \"x\" // mine\n}\n"),
    ("zed", ".config/zed/settings.json", "// Zed\n{\n  /* a, } */\n  \"theme\": \"http://x\",\n}\n"),
    ("windsurf", ".config/devin/mcp_config.json", "{\"mcpServers\": {\"other\": {\"command\": \"x\"}}}\n"),
    ("cline", ".cline/data/settings/cline_mcp_settings.json", "{\"mcpServers\": {\"other\": {}}}\n"),
    ("kilo", ".config/kilo/kilo.json", "{\"a\": 1}\n"),
    ("cursor", ".cursor/mcp.json", "{\"mcpServers\": {}}\n"),
    ("cursor", ".cursor/mcp.json", "{}\n"),
    ("goose", ".config/goose/config.yaml", "GOOSE_MODE: auto\n"),
    ("junie", ".junie/mcp/mcp.json", "{\"a\": [1, 2]}\n"),
    ("amp", ".config/amp/settings.json", "{\"amp.x\": true}\n"),
    ("goose", ".config/goose/config.yaml", "GOOSE_MODE: auto\nextensions:\n  other:\n    enabled: true\nlast: 1\n"),
    ("qwen", ".qwen/settings.json", "{\"a\": 1}\n"),
    ("kiro", ".kiro/settings/mcp.json", "{\"a\": 1}\n"),
    ("warp", ".warp/.mcp.json", "{\"a\": 1}\n"),
    ("droid", ".factory/mcp.json", "{\"a\": 1}\n"),
    #[cfg(target_os = "macos")]
    ("claude-desktop", "Library/Application Support/Claude/claude_desktop_config.json", "{\n  \"preferences\": {\n    \"a\": true\n  }\n}\n"),
    #[cfg(target_os = "macos")]
    ("vscode", "Library/Application Support/Code/User/mcp.json", "{\n\t\"servers\": {},\n\t\"inputs\": []\n}\n"),
    ("antigravity", ".gemini/config/mcp_config.json", "{\"a\": 1}\n"),
];

/// Files with hooks of the person's own, which come back byte for byte.
#[test]
fn hooks_and_unusual_files_are_restored_exactly() {
    let mine = r#"{"type":"command","command":"x"}"#;
    let hooks = [
        format!("{{\n  \"model\": \"x\",\n  \"hooks\": {{\n    \"Stop\": [{{\"hooks\": [{mine}]}}],\n    \"Other\": []\n  }},\n  \"z\": [1, 2]\n}}\n"),
        format!(r#"{{"a":1e3,"hooks":{{"PreToolUse":[{{"matcher":"Bash","hooks":[{mine}]}}]}}}}"#),
        "{\"hooks\": {}}\n".into(),
        "{\"hooks\":{\"Stop\":[]}}\n".into(),
        "{}\n".into(),
    ];
    let mut cases: Vec<_> = hooks.iter().map(|text| ("codex", ".codex/hooks.json", text.as_str())).collect();
    cases.push(("codex", ".codex/config.toml", "model = \"m\""));
    cases.push(("goose", ".config/goose/config.yaml", "A: 1"));
    for (id, file, text) in cases {
        let home = Home::new();
        home.write(file, text);
        let before = home.files();
        home.ok(&["install", id]);
        let once = home.files();
        home.ok(&["install", id]);
        assert_eq!(home.files(), once, "{text}");
        home.ok(&["uninstall", id]);
        assert_eq!(home.files(), before, "{text}");
    }
    // The link of an empty file stays, and nothing of ours is left in it.
    let home = Home::new();
    home.write("dotfiles/mcp.json", "");
    fs::create_dir(home.path(".cursor")).unwrap();
    symlink(home.path("dotfiles/mcp.json"), home.path(".cursor/mcp.json")).unwrap();
    home.ok(&["install", "cursor"]);
    home.ok(&["uninstall", "cursor"]);
    assert!(home.path(".cursor/mcp.json").is_symlink());
    assert_eq!(fs::read_to_string(home.path("dotfiles/mcp.json")).unwrap(), "");
}

struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Self {
        let home = Self(tempfile::tempdir().unwrap());
        let claude = home.path("tools/claude");
        fs::create_dir_all(claude.parent().unwrap()).unwrap();
        fs::write(
            &claude,
            "#!/bin/sh\necho \"$@\" >> \"$HOME/calls\"\nif [ \"$2\" = remove ]; then rm \"$HOME/.claude.json\"; \
             else printf '{\"mcpServers\":{\"memorie\":{\"command\":\"%s\",\"args\":[\"mcp\"]}}}' \"$7\" > \
             \"$HOME/.claude.json\"; fi\n",
        )
        .unwrap();
        fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
        home
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().canonicalize().unwrap().join(name)
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_memorie"))
            .args(args)
            .current_dir(self.0.path())
            .env_clear()
            .env("HOME", self.path(""))
            .env("PATH", format!("{}:/usr/bin:/bin", self.path("tools").display()))
            .env("MEMORIE_HOME", self.path(".memorie"))
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    fn files(&self) -> BTreeMap<PathBuf, String> {
        fn walk(dir: &Path, all: &mut BTreeMap<PathBuf, String>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if [".memorie", "tools", "calls"].iter().any(|name| path.ends_with(name)) {
                    continue;
                }
                if path.is_dir() { walk(&path, all) } else { all.insert(path.clone(), fs::read_to_string(&path).unwrap()); }
            }
        }
        let mut all = BTreeMap::new();
        walk(&self.path(""), &mut all);
        all
    }

    fn write(&self, name: &str, text: &str) {
        fs::create_dir_all(self.path(name).parent().unwrap()).unwrap();
        fs::write(self.path(name), text).unwrap();
    }
}

#[test]
fn every_agent_is_installed_twice_and_restored() {
    for (id, file, text) in EDITS {
        for has_file in [true, false] {
            let home = Home::new();
            if has_file {
                home.write(file, text);
            }
            let before = home.files();
            assert!(home.ok(&["install", id]).contains("is ready"), "{id}");
            let once = home.files();
            assert!(home.ok(&["agents"]).lines().any(|line| line.starts_with(&format!("{id} ")) && line.ends_with("ready in every project")), "{id}");
            home.ok(&["install", id]);
            assert_eq!(home.files(), once, "{id} changed the second time");
            let written = &once.iter().find(|(path, _)| path.to_string_lossy().contains(&file[..6]) && !path.ends_with("SKILL.md") && !path.ends_with("hooks.json")).unwrap().1;
            assert!(written.contains(".memorie/bin/memorie"), "{id}: {written}");
            home.ok(&["uninstall", id]);
            assert_eq!(home.files(), before, "{id} was not restored");
        }
    }
}

#[test]
fn claude_uses_its_own_command_and_keeps_the_rest() {
    let home = Home::new();
    home.write(".claude/settings.json", "{\n  \"model\": \"x\"\n}\n");
    let text = home.ok(&["install", "claude"]);
    assert!(text.contains("Claude Code is ready: MCP server, skills, hooks."), "{text}");
    let launcher = home.path(".memorie/bin/memorie");
    let add = format!("mcp add --scope user memorie -- {} mcp\n", launcher.display());
    home.ok(&["install", "claude"]);
    assert_eq!(fs::read_to_string(home.path("calls")).unwrap(), add);
    assert!(home.path(".claude/skills/memorie-map/SKILL.md").is_file());
    let share = fs::read_to_string(home.path(".claude/skills/memorie-share/SKILL.md")).unwrap();
    assert!(share.contains("memorie share --get") && share.contains("https://getmemorie.pages.dev"));
    // An older entry is updated.
    home.write(".claude.json", r#"{"mcpServers":{"memorie":{"command":"memorie","args":["mcp"]}}}"#);
    home.ok(&["install", "claude"]);
    assert!(fs::read_to_string(home.path(".claude.json")).unwrap().contains(".memorie/bin/memorie"));
    home.ok(&["uninstall", "claude"]);
    assert_eq!(fs::read_to_string(home.path(".claude/settings.json")).unwrap(), "{\n  \"model\": \"x\"\n}\n");
    assert!(!home.path(".claude/skills").exists() && !home.path(".claude.json").exists());
}

#[test]
fn what_cannot_be_merged_stays_as_it_is() {
    for (id, file, text) in [
        ("cursor", ".cursor/mcp.json", "{broken"),
        ("cursor", ".cursor/mcp.json", r#"{"mcpServers":{"memorie":{"command":"other"}}}"#),
        ("codex", ".codex/config.toml", "[mcp_servers.memorie]\ncommand = \"other\"\n"),
        ("codex", ".codex/config.toml", "mcp_servers = {}\n"),
        ("codex", ".codex/config.toml", "a = = 1\n"),
        ("goose", ".config/goose/config.yaml", "\t: {\n"),
        ("codex", ".codex/hooks.json", "{broken"),
        ("goose", ".config/goose/config.yaml", "extensions: {}\n"),
        ("claude", ".claude/settings.json", "{broken"),
        ("claude", ".claude.json", "{broken"),
        ("claude", ".claude.json", r#"{"mcpServers":{"memorie":{"command":"other"}}}"#),
        ("codex", ".agents/skills/memorie/SKILL.md", "mine"),
        ("roo", "x", "x"),
        ("nobody", "x", "x"),
    ] {
        let home = Home::new();
        home.write(file, text);
        let before = home.files();
        let output = home.run(&["install", id]);
        assert!(!output.status.success() && !output.stderr.is_empty(), "{id} {file}");
        assert_eq!(home.files(), before, "{id} {file}");
    }
}

#[test]
fn links_are_followed_only_inside_the_home_folder() {
    let (home, outside) = (Home::new(), tempfile::tempdir().unwrap());
    symlink(outside.path(), home.path(".cursor")).unwrap();
    assert!(!home.run(&["install", "cursor"]).status.success());
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    fs::remove_file(home.path(".cursor")).unwrap();
    fs::create_dir(home.path("dotfiles")).unwrap();
    symlink(home.path("dotfiles"), home.path(".cursor")).unwrap();
    home.ok(&["install", "cursor"]);
    assert!(home.path("dotfiles/mcp.json").is_file());
}

#[test]
fn shared_skills_stay_while_another_agent_uses_them() {
    let home = Home::new();
    home.ok(&["install", "codex"]);
    home.ok(&["install", "cursor"]);
    let skill = home.path(".agents/skills/memorie/SKILL.md");
    home.ok(&["uninstall", "codex"]);
    assert!(skill.is_file());
    home.ok(&["uninstall", "cursor"]);
    assert!(!skill.exists());
}

#[test]
fn codex_settings_added_later_survive() {
    let home = Home::new();
    home.ok(&["install", "codex"]);
    let file = home.path(".codex/config.toml");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, format!("{text}startup_timeout_sec = 20\n\n[mcp_servers.memorie.env]\nA = \"1\"\n\n[projects.\"/x\"]\ntrust_level = \"trusted\"\n")).unwrap();
    let before = fs::read_to_string(&file).unwrap();
    home.ok(&["install", "codex"]);
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
    home.ok(&["uninstall", "codex"]);
    assert_eq!(fs::read_to_string(&file).unwrap().trim(), "[projects.\"/x\"]\ntrust_level = \"trusted\"");
}

#[test]
fn without_a_name_it_installs_every_agent_it_finds() {
    let home = Home::new();
    let text = home.ok(&["install"]);
    assert!(text.contains("Claude Code is ready") && text.contains("any other agent"), "{text}");
    fs::remove_file(home.path("tools/claude")).unwrap();
    home.ok(&["uninstall", "codex"]);
    let output = home.run(&["uninstall", "claude"]);
    assert!(!output.status.success(), "it must say that Claude Code's command is missing");
    assert!(!home.path(".claude/skills").exists() && !home.path(".claude/settings.json").exists());
}

/// Runs again in a process with its own home folder, because the shell's `PATH` is asked once.
#[test]
fn a_new_terminal_finds_the_command() {
    if std::env::var_os("MEMORIE_TEST_SHELL").is_some() {
        let launcher = agent::launcher().unwrap();
        let linked = agent::link_command(&launcher).unwrap().expect("no folder was chosen");
        assert!(linked.ends_with(".local/bin/memorie"), "{linked:?}");
        assert_eq!(agent::command_name(), "memorie");
        fs::remove_file(linked).unwrap();
        assert_eq!(agent::command_name(), "~/.memorie/bin/memorie");
        return;
    }
    let home = Home::new();
    home.ok(&["install", "cursor"]);
    home.write(".profile", "PATH=\"$HOME/.local/bin:$PATH\"; export PATH\n");
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "a_new_terminal_finds_the_command"])
        .env_remove("MEMORIE_HOME")
        .env("HOME", home.path(""))
        .env("SHELL", "/bin/sh")
        .env("MEMORIE_TEST_SHELL", "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
}

/// With the usual umask, whichever command creates it. Cursor alone writes there only when `MEMORIE_HOME` puts the
/// launcher in it.
#[test]
fn the_data_folder_is_only_for_its_user() {
    let usual = if cfg!(target_os = "macos") { "Library/Application Support/memorie" } else { ".local/share/memorie" };
    for (args, chosen) in [
        (["install", "cursor", ""], Some("data")),
        (["install", "cursor", ""], None),
        (["install", "claude", ""], None),
        (["faults", "--to", "mine/faults.md"], None),
    ] {
        let home = Home::new();
        let run = || {
            let mut command = Command::new("/bin/sh");
            command
                .args(["-c", "umask 022; exec \"$0\" \"$@\"", env!("CARGO_BIN_EXE_memorie")])
                .args(args.iter().filter(|arg| !arg.is_empty()))
                .current_dir(home.0.path())
                .env_clear()
                .env("HOME", home.path(""))
                .env("PATH", format!("{}:/usr/bin:/bin", home.path("tools").display()));
            if let Some(chosen) = chosen {
                command.env("MEMORIE_HOME", home.path(chosen));
            }
            let output = command.output().unwrap();
            assert!(output.status.success(), "{args:?}: {output:?}");
        };
        let private = |folder: &Path| {
            let mode = fs::metadata(folder).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700, "{args:?}: {}", folder.display());
        };
        let mut folders = vec![];
        if args[1] != "cursor" || chosen.is_some() {
            folders.push(home.path(chosen.unwrap_or(usual)));
        }
        if args[0] == "install" && chosen.is_none() {
            folders.push(home.path(".memorie"));
        }
        run();
        folders.iter().for_each(|folder| private(folder));
        // One an earlier version left open is closed.
        for folder in &folders {
            fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
        }
        run();
        folders.iter().for_each(|folder| private(folder));
    }
}
