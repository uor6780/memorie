//! Every agent, from its own configuration file to its first saved words.

use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env,
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Output, Stdio},
    thread,
};

/// Id, configuration file, key that holds the servers, and the name the client sends.
const JSON_CLIENTS: &[(&str, &str, &str, &str)] = &[
    ("claude", ".mcp.json", "mcpServers", "claude-code"),
    ("cursor", ".cursor/mcp.json", "mcpServers", "cursor-vscode"),
    ("vscode", ".mcp.json", "mcpServers", "Visual Studio Code"),
    ("copilot-cli", ".github/mcp.json", "mcpServers", "github-copilot-cli"),
    ("gemini", ".gemini/settings.json", "mcpServers", "gemini-cli-mcp-client"),
    ("opencode", "opencode.json", "mcp", "opencode"),
    ("zed", ".zed/settings.json", "context_servers", "Zed"),
    ("windsurf", ".devin/mcp_config.json", "mcpServers", "windsurf-client"),
    ("roo", ".roo/mcp.json", "mcpServers", "Roo Code"),
    ("kilo", "kilo.json", "mcp", "Kilo Code"),
    ("junie", ".junie/mcp/mcp.json", "mcpServers", "junie"),
    ("amp", ".amp/settings.json", "amp.mcpServers", "amp"),
    ("qwen", ".qwen/settings.json", "mcpServers", "qwen-code"),
    ("kiro", ".kiro/settings/mcp.json", "mcpServers", "kiro"),
    ("warp", ".warp/.mcp.json", "mcpServers", "warp"),
    ("droid", ".factory/mcp.json", "mcpServers", "factory-droid"),
    ("antigravity", ".agents/mcp_config.json", "mcpServers", "antigravity-client"),
];
/// Their files hold a command and a list of arguments, both written as JSON strings.
const TEXT_CLIENTS: &[(&str, &str, &str, &str)] = &[
    ("codex", ".codex/config.toml", " = ", "codex-mcp-client"),
    ("continue", ".continue/mcpServers/memorie.yaml", ": ", "continue-client"),
];

struct Place {
    _dir: tempfile::TempDir,
    home: PathBuf,
    project: PathBuf,
    program: PathBuf,
}

impl Place {
    /// A project and a program under folders with spaces, accents and quotes.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let (home, project) = (base.join("home"), base.join("L'été of \"Ana\" $HOME"));
        let folder = base.join("Mis programas d'été");
        for path in [&home, &folder, &project.join("src"), &project.join(".git/info")] {
            fs::create_dir_all(path).unwrap();
        }
        fs::write(project.join(".git/info/exclude"), "# mine\n*.tmp\n").unwrap();
        fs::write(project.join("src/cart.rs"), "pub fn total() {}\n").unwrap();
        fs::write(project.join("src/mail é.rs"), "pub fn send() {}\n").unwrap();
        let program = folder.join("memorie");
        if fs::hard_link(env!("CARGO_BIN_EXE_memorie"), &program).is_err() {
            fs::copy(env!("CARGO_BIN_EXE_memorie"), &program).unwrap();
        }
        Self { _dir: dir, home, project, program }
    }

    fn run(&self, args: &[&str], input: &str) -> Output {
        let mut child = Command::new(&self.program)
            .args(args)
            .current_dir(&self.project)
            .env("MEMORIE_HOME", &self.home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        child.wait_with_output().unwrap()
    }

    fn ok(&self, args: &[&str], input: &str) -> String {
        let output = self.run(args, input);
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    fn export(&self) -> Value {
        serde_json::from_str(&self.ok(&["export"], "")).unwrap()
    }

    /// The command as the client reads it from its own file.
    fn configured(&self, id: &str) -> Vec<String> {
        let texts = |value: &Value| -> Vec<String> { serde_json::from_value(value.clone()).unwrap() };
        if let Some((_, file, key, _)) = JSON_CLIENTS.iter().find(|client| client.0 == id) {
            let settings: Value =
                serde_json::from_str(&fs::read_to_string(self.project.join(file)).unwrap()).unwrap();
            let entry = &settings[key]["memorie"];
            if entry["command"].is_array() {
                return texts(&entry["command"]);
            }
            return [vec![entry["command"].as_str().unwrap().to_owned()], texts(&entry["args"])].concat();
        }
        let (_, file, sign, _) = TEXT_CLIENTS.iter().find(|client| client.0 == id).unwrap();
        let text = fs::read_to_string(self.project.join(file)).unwrap();
        let value = |name: &str| -> Value {
            let start = format!("{name}{sign}");
            let line = text.lines().find_map(|line| line.trim().strip_prefix(&start)).unwrap();
            serde_json::from_str(line).unwrap()
        };
        [vec![value("command").as_str().unwrap().to_owned()], texts(&value("args"))].concat()
    }

    fn chat(&self, id: &str, name: &str) -> Chat {
        Chat::start(&self.configured(id), &self.home, name)
    }
}

struct Chat {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Chat {
    /// Starts in the root folder, because not every client starts servers in the project.
    fn start(command: &[String], home: &Path, name: &str) -> Self {
        let mut child = Command::new(&command[0])
            .args(&command[1..])
            .current_dir("/")
            .env("MEMORIE_HOME", home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut chat = Self { child, input, output };
        let hello = json!({ "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": { "name": name, "version": "1" } });
        assert_eq!(chat.send("initialize", hello)["result"]["serverInfo"]["name"], "memorie");
        writeln!(chat.input, r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#).unwrap();
        assert_eq!(chat.send("tools/list", json!({}))["result"]["tools"].as_array().unwrap().len(), 8);
        chat
    }

    fn send(&mut self, method: &str, params: Value) -> Value {
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        writeln!(self.input, "{request}").unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn tool(&mut self, name: &str, arguments: Value) -> String {
        let answer = self.send("tools/call", json!({ "name": name, "arguments": arguments }));
        let text = answer["result"]["content"][0]["text"].as_str().unwrap().to_owned();
        assert_eq!(answer["result"]["isError"], false, "{text}");
        text
    }
}

impl Drop for Chat {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Every folder and every file with its bytes.
fn tree(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path.clone());
                found.insert(path, None);
            } else {
                let bytes = fs::read(&path).unwrap();
                found.insert(path, Some(bytes));
            }
        }
    }
    found
}

fn all_clients() -> impl Iterator<Item = (&'static str, &'static str)> {
    JSON_CLIENTS.iter().chain(TEXT_CLIENTS).map(|client| (client.0, client.3))
}

#[test]
fn every_client_connects_from_its_own_file_and_shares_what_it_learns() {
    let place = Place::new();
    let before = tree(&place.project);
    let mut last: Option<String> = None;
    for (id, name) in all_clients() {
        place.ok(&["connect", id], "");
        assert_eq!(place.export()["connected"][id], true, "{id}");
        let mut chat = place.chat(id, name);
        let map = chat.tool("memory_map", json!({}));
        assert!(map.contains("src"), "{id}: {map}");
        if let Some(last) = &last {
            assert!(map.contains(&format!("Flow of {last}.")), "{id} misses {last}:\n{map}");
        }
        chat.tool("memory_learn", json!({ "batch": {
            "flows": [{ "name": format!("Flow of {id}."), "steps": [
                { "path": "src/cart.rs", "does": "Adds up" }, { "path": "src/mail é.rs", "does": "Emails" },
            ] }],
            "notes": [{ "kind": "finding", "text": format!("The zebra{} rule holds", id.replace('-', "")) }],
        } }));
        let query = json!({ "query": format!("zebra{}", id.replace('-', "")) });
        assert!(chat.tool("memory_search", query.clone()).contains("rule holds"), "{id}");
        // Another brand sees it, with who wrote it.
        let reader = Chat::start(&place.configured(id), &place.home, "Example Reader")
            .tool("memory_search", query);
        assert!(reader.contains("rule holds") && reader.contains(&format!("by {id},")), "{id}: {reader}");
        let data = place.export();
        let flow = data["flows"].as_array().unwrap().iter()
            .find(|flow| flow["name"] == format!("Flow of {id}.")).unwrap();
        assert_eq!(flow["author"], id);
        drop(chat);
        place.ok(&["disconnect", id], "");
        assert_eq!(tree(&place.project), before, "{id} left something behind");
        last = Some(id.to_owned());
    }
}

#[test]
fn agents_connected_by_hand_work_from_the_printed_text() {
    let place = Place::new();
    let before = tree(&place.project);
    for (client, name) in [("cline", "Cline"), ("goose", "goose"), ("Brand New Agent", "Brand New Agent")] {
        let output = place.run(&["connect", client], "");
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        let line = text.lines().find(|line| line.starts_with(r#"{"mcpServers""#)).expect("a server to copy");
        let entry = &serde_json::from_str::<Value>(line).unwrap()["mcpServers"]["memorie"];
        let mut command = vec![entry["command"].as_str().unwrap().to_owned()];
        command.extend(serde_json::from_value::<Vec<String>>(entry["args"].clone()).unwrap());
        assert!(Chat::start(&command, &place.home, name).tool("memory_map", json!({})).contains("src"));

        let shell = text.split("run `").nth(1).unwrap().split('`').next().unwrap();
        let run = Command::new("sh").arg("-c").arg(shell).current_dir("/")
            .env("MEMORIE_HOME", &place.home).output().unwrap();
        assert!(run.status.success(), "{shell}: {run:?}");
        assert_eq!(tree(&place.project), before);
    }
}

#[test]
fn an_agent_with_only_a_shell_reads_and_teaches() {
    let place = Place::new();
    assert!(place.ok(&["guide"], "").contains("memorie"));
    assert!(place.ok(&["map"], "").contains("src"));
    let batch = r#"{"files": [{"path": "./src/mail é.rs", "purpose": "Sends the zebra receipt"}]}"#;
    place.ok(&["learn", "--author", "Shell Agent"], batch);
    assert!(place.ok(&["map", "src/mail é.rs"], "").contains("zebra receipt"));
    assert!(place.ok(&["search", "zebra"], "").contains("mail é.rs"));
    place.ok(&["note", "Prices are in cents", "--author", "Shell Agent", "--file", "src/cart.rs"], "");
    assert!(place.ok(&["notes"], "").contains("in cents"));
    place.ok(&["errors"], "");
    let data = place.export();
    assert_eq!(data["purposes"][0]["author"], "shell-agent");
    assert_eq!(data["notes"][0]["author"], "shell-agent");
}

#[test]
fn an_agent_with_only_files_reads_and_teaches() {
    let place = Place::new();
    let before = tree(&place.project);
    let printed = place.ok(&["connect", "other"], "");
    assert!(printed.contains("Paste this"), "{printed}");
    let folder = place.project.join(".memorie");
    assert!(fs::read_to_string(folder.join("README.md")).unwrap().contains("inbox"));
    assert!(fs::read_to_string(folder.join("MAP.md")).unwrap().contains("src"));

    let batch = r#"{"files": [{"path": "src/cart.rs", "purpose": "Adds up the zebra order"}]}"#;
    fs::write(folder.join("inbox/fileagent-1.json"), batch).unwrap();
    // Any client that works on the project takes it in.
    place.ok(&["connect", "claude"], "");
    let mut claude = place.chat("claude", "claude-code");
    assert!(claude.tool("memory_map", json!({})).contains("zebra order"));
    claude.tool("memory_learn", json!({ "project": "Shop of striped things" }));
    drop(claude);
    let map = fs::read_to_string(folder.join("MAP.md")).unwrap();
    assert!(map.contains("zebra order") && map.contains("Shop of striped things"), "{map}");
    let data = place.export();
    assert!(data["purposes"].as_array().unwrap().iter().any(|p| p["author"] == "fileagent"));
    assert!(!data["files"].to_string().contains(".memorie"), "the bridge is not part of the project");

    // What is still in the inbox is saved before the folder goes.
    fs::write(folder.join("inbox/fileagent-2.json"),
        r#"{"files": [{"path": "src/mail é.rs", "purpose": "Emails the zebra"}]}"#).unwrap();
    place.ok(&["disconnect", "other"], "");
    place.ok(&["disconnect", "claude"], "");
    assert_eq!(tree(&place.project), before);
    assert!(place.ok(&["map"], "").contains("Emails the zebra"));
}

#[test]
fn six_clients_write_at_once() {
    const WRITES: usize = 8;
    let place = Place::new();
    let clients: Vec<_> = all_clients().filter(|(id, _)| *id != "vscode").take(6).collect();
    for (id, _) in &clients {
        place.ok(&["connect", id], "");
    }
    thread::scope(|scope| {
        for (id, name) in &clients {
            let place = &place;
            scope.spawn(move || {
                let mut chat = place.chat(id, name);
                for at in 0..WRITES {
                    chat.tool("memory_learn", json!({
                        "files": [{ "path": "src/cart.rs", "purpose": format!("Version {at} by {id}") }],
                        "flows": [{ "name": format!("{id} {at}"), "steps": [
                            { "path": "src/cart.rs", "does": "Adds up" }, { "path": "src/mail é.rs", "does": "Emails" },
                        ] }],
                        "notes": [{ "kind": "finding", "text": format!("Fact {at} from {id}") }],
                    }));
                    chat.tool("memory_map", json!({}));
                }
            });
        }
    });
    let data = place.export();
    for (id, _) in &clients {
        for kind in ["flows", "notes"] {
            let saved = data[kind].as_array().unwrap().iter().filter(|item| item["author"] == *id).count();
            assert_eq!(saved, WRITES, "{kind} by {id}");
        }
    }
    assert_eq!(data["purposes"].as_array().unwrap().len(), 1);
}

#[test]
fn shared_settings_run_the_program_by_name_and_come_back_byte_for_byte() {
    let place = Place::new();
    let git = |args: &[&str]| {
        assert!(Command::new("git").args(args).current_dir(&place.project).status().unwrap().success());
    };
    git(&["init", "-q"]);
    let path = env::join_paths(
        [place.program.parent().unwrap().to_owned()]
            .into_iter()
            .chain(env::split_paths(&env::var_os("PATH").unwrap())),
    )
    .unwrap();
    for (id, file, key, name) in JSON_CLIENTS {
        let file = place.project.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, format!("{{\n    \"theme\": \"clair d'été\",\n    \"{key}\": {{\n        \
             \"mine\": {{\n            \"command\": \"x\", \"args\": [\"-y\", \"é\"]\n        }}\n    }}\n}}")).unwrap();
        git(&["add", "-f", file.to_str().unwrap()]);
        let before = tree(&place.project);
        place.ok(&["connect", id], "");
        let command = place.configured(id);
        assert_eq!(command, ["memorie", "mcp"], "{id}: no local paths in Git");
        let output = Command::new("sh")
            .args(["-c", "echo '{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"memory_map\"}}' | memorie mcp"])
            .current_dir(&place.project)
            .env("PATH", &path)
            .env("MEMORIE_HOME", &place.home)
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&output.stdout).contains("src"), "{name}: {output:?}");
        place.ok(&["disconnect", id], "");
        let after = tree(&place.project);
        let changed: Vec<_> = before.keys().chain(after.keys())
            .filter(|path| before.get(*path) != after.get(*path)).collect();
        assert!(changed.is_empty(), "{id} changed {changed:?}: {}", fs::read_to_string(&file).unwrap());
    }
}

fn option(launcher: &Path, id: &str) -> agent::ConnectOption {
    agent::connect_options(launcher).into_iter().find(|option| option.id == id).unwrap()
}

/// The command inside the line for the agent, run by a real shell from `project`.
fn paste(place: &Place, id: &str) -> Output {
    let program = place.home.join("bin/memorie");
    let command = format!("'{}' join --agent {id}", program.display());
    Command::new("sh")
        .args(["-c", &command])
        .current_dir(&place.project)
        .env("MEMORIE_HOME", &place.home)
        .output()
        .unwrap()
}

/// The application leaves the launcher here when it starts.
#[cfg(unix)]
fn install(place: &Place) {
    fs::create_dir_all(place.home.join("bin")).unwrap();
    std::os::unix::fs::symlink(&place.program, place.home.join("bin/memorie")).unwrap();
}

#[cfg(unix)]
#[test]
fn every_line_for_an_agent_runs_in_a_real_shell() {
    let place = Place::new();
    install(&place);
    for option in agent::connect_options(&place.home.join("bin/memorie")) {
        let output = paste(&place, option.id);
        assert!(output.status.success(), "{}: {output:?}", option.id);
        let text = String::from_utf8(output.stdout).unwrap();
        let by_hand = ["claude-desktop", "cline", "goose", "other"].contains(&option.id);
        let expected = if by_hand { "MCP is not set up".to_owned() } else { format!("Connected {}", option.id) };
        assert!(text.contains(&expected) && text.contains("RIGHT NOW"), "{}: {text}", option.id);
    }
}

#[cfg(unix)]
#[test]
fn the_launcher_lives_in_the_home_folder_and_the_old_one_keeps_working() {
    let place = Place::new();
    let account = place.home.join("account");
    let data = if cfg!(target_os = "macos") { "Library/Application Support" } else { ".local/share" };
    let old = account.join(data).join("memorie/bin/memorie");
    let join = |program: &Path| {
        let output = Command::new(program)
            .args(["join", "--agent", "codex"])
            .current_dir(&place.project)
            .env("HOME", &account)
            .env_remove("MEMORIE_HOME")
            .env_remove("XDG_DATA_HOME")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    fs::create_dir_all(&account).unwrap();
    join(&place.program);
    let launcher = account.join(".memorie/bin/memorie");
    assert_eq!(fs::read_link(&launcher).unwrap(), place.program);
    assert_eq!(place.configured("codex")[0], launcher.to_str().unwrap());
    assert!(!old.exists() && account.join(data).join("memorie/registry.json").is_file());

    // The application moved since the old one was made.
    fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink("/gone/memorie", &old).unwrap();
    join(&launcher);
    assert_eq!(fs::read_link(&old).unwrap(), place.program);
}

#[cfg(unix)]
#[test]
fn a_blocked_folder_says_to_ask_the_person() {
    use std::os::unix::fs::PermissionsExt;
    let place = Place::new();
    fs::set_permissions(&place.home, fs::Permissions::from_mode(0o500)).unwrap();
    let output = place.run(&["join", "--agent", "codex"], "");
    fs::set_permissions(&place.home, fs::Permissions::from_mode(0o700)).unwrap();
    let error = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(!output.status.success() && error.contains("ask the person for permission"), "{error}");
}

#[cfg(unix)]
#[test]
fn an_agent_joins_twice_from_a_real_shell() {
    let place = Place::new();
    install(&place);

    let first = paste(&place, "codex");
    assert!(first.status.success(), "{first:?}");
    let text = String::from_utf8(first.stdout).unwrap();
    for part in ["Connected codex", "RIGHT NOW", "guide build-map", "cart.rs"] {
        assert!(text.contains(part), "{part}: {text}");
    }
    let before = tree(&place.project);
    let second = paste(&place, "codex");
    assert!(second.status.success(), "{second:?}");
    assert_eq!(tree(&place.project), before);

    let registry: Value =
        serde_json::from_slice(&fs::read(place.home.join("registry.json")).unwrap()).unwrap();
    assert_eq!(registry.as_array().unwrap().len(), 1);
    assert_eq!(registry[0]["root"], place.project.to_str().unwrap());
    // The configuration uses the stable path, and an agent can start it.
    let launcher = place.home.join("bin/memorie");
    assert_eq!(place.configured("codex")[0], launcher.to_str().unwrap());
    assert_eq!(fs::read_link(&launcher).unwrap(), place.program);
    let mut chat = place.chat("codex", "codex-mcp-client");
    assert!(chat.tool("memory_map", json!({})).contains("cart.rs"));

    // An unknown agent still gets the commands, and what it prints runs as it is.
    let other = paste(&place, "other");
    assert!(other.status.success(), "{other:?}");
    let text = String::from_utf8(other.stdout).unwrap();
    assert!(text.contains("without it"), "{text}");
    let guide = text.lines().find(|line| line.ends_with(" guide build-map")).unwrap();
    let guide = Command::new("sh").args(["-c", guide]).current_dir(&place.project).output().unwrap();
    assert!(guide.status.success() && !guide.stdout.is_empty(), "{guide:?}");
}

#[test]
fn joining_from_a_wide_folder_changes_nothing() {
    let place = Place::new();
    for folder in ["/", "/usr"] {
        let output = place.run(&["join", "--agent", "codex", "--project", folder], "");
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("is not a project"), "{output:?}");
    }
    assert!(!place.home.exists() || !place.home.join("registry.json").exists());
}

#[cfg(unix)]
#[test]
fn the_manual_settings_serve_the_project_it_starts_in() {
    let place = Place::new();
    let settings: Value = serde_json::from_str(&option(&place.program, "other").manual.text).unwrap();
    let server = &settings["mcpServers"]["memorie"];
    let mut child = Command::new(server["command"].as_str().unwrap())
        .args(serde_json::from_value::<Vec<String>>(server["args"].clone()).unwrap())
        .current_dir(&place.project)
        .env("MEMORIE_HOME", &place.home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut ask = |method: &str, params: Value| {
        writeln!(input, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})).unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        line
    };
    let client = json!({"name": "some-agent", "version": "1"});
    ask("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": client}));
    let registry = place.home.join("registry.json");
    assert!(!registry.exists(), "initialize alone registers nothing");
    let map = ask("tools/call", json!({"name": "memory_map", "arguments": {}}));
    assert!(map.contains("cart.rs"), "{map}");
    assert!(fs::read_to_string(&registry).unwrap().contains("L'"), "the project is in the list");
    drop(input);
    child.wait().unwrap();
}
