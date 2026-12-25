use super::*;

const EXE: &str = "/opt/My Tools/memorie";

fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q"]).unwrap();
    dir
}

fn put(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn get(root: &Path, file: &str) -> String {
    fs::read_to_string(root.join(file)).unwrap()
}

#[test]
fn claude_round_trip_keeps_what_was_there() {
    let dir = project();
    let root = dir.path();
    let settings = r#"{"zeta": 1, "hooks": {"Stop": [{"hooks": [{"type": "command", "command": "say hook claude"}]}], "Other": []}, "alpha": {"b": 1, "a": 2}}"#;
    let mcp = r#"{"mcpServers": {"mine": {"command": "x"}}}"#;
    put(root, CLAUDE_SETTINGS, settings);
    put(root, CLAUDE_MCP, mcp);
    assert!(!status(root, Agent::Claude));

    connect(root, Agent::Claude, Path::new(EXE)).unwrap();
    let first = get(root, CLAUDE_SETTINGS);
    connect(root, Agent::Claude, Path::new(EXE)).unwrap();
    assert_eq!(first, get(root, CLAUDE_SETTINGS));
    assert!(status(root, Agent::Claude));
    let value: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(value["hooks"]["Stop"].as_array().unwrap().len(), 2);
    assert_eq!(
        value["hooks"]["Stop"][1]["hooks"][0]["command"],
        "'/opt/My Tools/memorie' hook claude"
    );
    let keys: Vec<_> = value.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["zeta", "hooks", "alpha", "enabledMcpjsonServers"]);

    disconnect(root, Agent::Claude).unwrap();
    assert!(!status(root, Agent::Claude));
    let parse = |text: &str| serde_json::from_str::<Value>(text).unwrap();
    assert_eq!(parse(&get(root, CLAUDE_SETTINGS)), parse(settings));
    assert_eq!(parse(&get(root, CLAUDE_MCP)), parse(mcp));
}

#[test]
fn disconnect_without_connect_changes_nothing() {
    let dir = project();
    let root = dir.path();
    put(root, CLAUDE_SETTINGS, "{\"a\":1}");
    put(root, CLAUDE_MCP, "{\"b\":2}");
    for agent in Agent::ALL {
        disconnect(root, agent).unwrap();
    }
    assert_eq!(get(root, CLAUDE_SETTINGS), "{\"a\":1}");
    assert_eq!(get(root, CLAUDE_MCP), "{\"b\":2}");
}

#[test]
fn codex_round_trip_keeps_what_was_there() {
    let dir = project();
    let root = dir.path();
    let config = "# mine\nmodel = \"m\"\n[mcp_servers.other]\ncommand = \"x\"\n";
    put(root, CODEX_CONFIG, config);
    for _ in 0..2 {
        connect(root, Agent::Codex, Path::new(EXE)).unwrap();
    }
    assert!(status(root, Agent::Codex));
    let written = get(root, CODEX_CONFIG);
    assert!(written.starts_with(config));
    assert_eq!(written.matches("[mcp_servers.memorie]").count(), 1);
    assert!(written.contains("command = \"/opt/My Tools/memorie\"\n"));

    disconnect(root, Agent::Codex).unwrap();
    assert_eq!(get(root, CODEX_CONFIG), config);
    assert!(!root.join(CODEX_HOOKS).exists());
}

#[test]
fn disconnect_leaves_no_empty_folders() {
    let dir = project();
    let root = dir.path();
    put(root, ".claude/commands/mine.md", "mine");
    for agent in Agent::ALL {
        connect(root, agent, Path::new(EXE)).unwrap();
        disconnect(root, agent).unwrap();
    }
    assert_eq!(get(root, ".claude/commands/mine.md"), "mine");
    assert!(!root.join(".codex").exists());
}

#[test]
fn broken_configuration_is_left_alone() {
    let dir = project();
    let root = dir.path();
    put(root, CLAUDE_MCP, "{ not json");
    assert!(connect(root, Agent::Claude, Path::new(EXE)).is_err());
    assert_eq!(get(root, CLAUDE_MCP), "{ not json");
    assert!(!root.join(CLAUDE_SETTINGS).exists());

    let inline = "mcp_servers = { a = { command = \"x\" } }\n";
    put(root, CODEX_CONFIG, inline);
    assert!(connect(root, Agent::Codex, Path::new(EXE)).is_err());
    assert_eq!(get(root, CODEX_CONFIG), inline);
    assert!(!root.join(CODEX_HOOKS).exists());
}

#[test]
fn local_paths_stay_out_of_git() {
    let dir = project();
    let root = dir.path();
    put(root, CLAUDE_MCP, "{}");
    git(root, &["add", CLAUDE_MCP]).unwrap();
    for agent in Agent::ALL {
        connect(root, agent, Path::new(EXE)).unwrap();
    }
    assert!(!get(root, CLAUDE_MCP).contains("/opt"));
    assert!(get(root, CLAUDE_SETTINGS).contains("/opt"));
    assert_eq!(git(root, &["ls-files", "--others", "--exclude-standard"]).unwrap(), "");
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_project_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (root, home) = (dir.path().join("project"), dir.path().join("home"));
    fs::create_dir(&root).unwrap();
    fs::create_dir(&home).unwrap();
    fs::write(home.join("settings.local.json"), "{}").unwrap();
    std::os::unix::fs::symlink("../home", root.join(".claude")).unwrap();
    assert!(connect(&root, Agent::Claude, Path::new("/opt/memorie")).is_err());
    assert_eq!(fs::read_to_string(home.join("settings.local.json")).unwrap(), "{}");
    assert!(!root.join(".mcp.json").exists());
}

#[test]
fn a_server_named_memorie_in_the_servers_table_is_kept() {
    for config in ["[mcp_servers]\nmemorie = { command = \"x\" }\n", "mcp_servers.memorie.command = \"x\"\n"] {
        assert!(add_codex_server(config, "memorie", &[]).is_err(), "{config}");
    }
}

#[test]
fn a_first_request_has_a_command_for_each_part_and_all_of_them_go() {
    let mut settings = json!({"hooks": {"UserPromptSubmit": [{"hooks": [{"type": "command", "command": "other hook claude --part two"}]}]}});
    let before = settings.clone();
    for _ in 0..2 {
        add_hooks(&mut settings, Agent::Claude, "/opt/memorie").unwrap();
    }
    let commands: Vec<&str> = settings["hooks"]["UserPromptSubmit"][1]["hooks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hook| hook["command"].as_str().unwrap())
        .collect();
    assert_eq!(commands.len(), PARTS);
    assert_eq!((commands[0], commands[1]), ("/opt/memorie hook claude", "/opt/memorie hook claude --part 2"));
    assert_eq!(settings["hooks"]["SessionStart"][0]["hooks"].as_array().unwrap().len(), 1);
    remove_hooks(&mut settings, Agent::Claude);
    assert_eq!(settings, before);
}
