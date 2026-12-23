//! One MCP server for every project, driven over real standard input and output.

use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

struct Session {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Session {
    fn start(home: &Path, cwd: &Path, capabilities: Value) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_memorie"))
            .arg("mcp")
            .current_dir(cwd)
            .env("MEMORIE_HOME", home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut session = Self {
            input: child.stdin.take(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
        };
        session.ask(1, "initialize", json!({
            "protocolVersion": "2025-06-18", "capabilities": capabilities,
            "clientInfo": { "name": "claude-code", "version": "1" },
        }));
        assert_eq!(session.read()["id"], 1);
        session.write(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        session
    }

    fn write(&mut self, message: Value) {
        writeln!(self.input.as_mut().unwrap(), "{message}").unwrap();
    }

    fn ask(&mut self, id: i64, method: &str, params: Value) {
        self.write(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn tool(&mut self, name: &str, arguments: Value) -> (String, bool) {
        self.ask(5, "tools/call", json!({ "name": name, "arguments": arguments }));
        read_tool(&self.read())
    }

    fn give_roots(&mut self, folders: &[&Path]) {
        let question = self.read();
        assert_eq!(question["method"], "roots/list", "{question}");
        let roots: Vec<_> = folders
            .iter()
            .map(|folder| json!({ "uri": format!("file://{}", folder.display()).replace(' ', "%20") }))
            .collect();
        self.write(json!({ "jsonrpc": "2.0", "id": question["id"], "result": { "roots": roots } }));
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.input.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn read_tool(answer: &Value) -> (String, bool) {
    assert_eq!(answer["id"], 5, "{answer}");
    let result = &answer["result"];
    (
        result["content"][0]["text"].as_str().unwrap().to_owned(),
        result["isError"].as_bool().unwrap(),
    )
}

fn project(dir: &Path, name: &str, has_git: bool) -> PathBuf {
    let root = dir.join(name);
    fs::create_dir_all(root.join(if has_git { ".git" } else { "src" })).unwrap();
    fs::write(root.join(format!("{}.rs", name.replace(' ', "_"))), "fn main() {}\n").unwrap();
    fs::canonicalize(root).unwrap()
}

fn registered(home: &Path) -> Vec<PathBuf> {
    let Ok(bytes) = fs::read(home.join("registry.json")) else {
        return Vec::new();
    };
    let list: Value = serde_json::from_slice(&bytes).unwrap();
    let mut roots: Vec<PathBuf> =
        list.as_array().unwrap().iter().map(|item| item["root"].as_str().unwrap().into()).collect();
    roots.sort();
    roots
}

#[test]
fn the_current_folder_is_the_project_once_it_is_used() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let root = project(dir.path(), "shop", true);
    fs::create_dir(root.join("deep")).unwrap();
    // It could be asked for roots, but there is no need.
    let mut session = Session::start(&home, &root.join("deep"), json!({ "roots": {} }));
    session.ask(2, "tools/list", json!({}));
    assert!(!session.read().to_string().contains("absolute path"));
    assert!(registered(&home).is_empty());
    let (map, failed) = session.tool("memory_map", json!({}));
    assert!(!failed && map.contains("shop.rs"), "{map}");
    assert_eq!(registered(&home), [root]);
}

#[test]
fn an_agent_without_roots_is_told_to_name_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let (shop, blog) = (project(dir.path(), "shop", false), project(dir.path(), "blog", true));
    let mut session = Session::start(&home, Path::new("/"), json!({}));
    session.ask(2, "tools/list", json!({}));
    assert_eq!(session.read().to_string().matches("absolute path").count(), 7);
    assert!(!session.tool("memory_guide", json!({})).1);
    let (help, failed) = session.tool("memory_map", json!({}));
    assert!(failed && help.contains("\"project\""), "{help}");
    for wrong in ["/", "shop", "/no/such/folder"] {
        assert!(session.tool("memory_map", json!({ "project": wrong })).1);
    }
    assert!(registered(&home).is_empty());

    let note = |text: &str, root: &Path| json!({ "kind": "decision", "text": text, "project": root });
    assert!(!session.tool("memory_note", note("The shop sells tea", &shop)).1);
    // While only one was named, it is the one meant.
    assert!(session.tool("memory_search", json!({ "query": "tea" })).0.contains("sells tea"));
    assert!(!session.tool("memory_note", note("The blog is weekly", &blog)).1);
    assert!(session.tool("memory_search", json!({ "query": "tea" })).1);
    let (found, _) = session.tool("memory_search", json!({ "query": "tea", "project": blog }));
    assert!(!found.contains("sells tea"), "{found}");
    // A batch without its wrapper describes the project in the same word.
    let (_, failed) = session.tool("memory_learn", json!({ "project": "A shop" }));
    assert!(failed);
    let (saved, failed) = session.tool("memory_learn", json!({ "batch": { "project": "A tea shop" }, "project": shop }));
    assert!(!failed, "{saved}");
    assert_eq!(registered(&home), [blog, shop]);
}

#[test]
fn the_client_tells_which_folders_it_has_open() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let plain = project(dir.path(), "plain", false);
    let (shop, blog) = (project(dir.path(), "tea shop", true), project(dir.path(), "blog", true));
    let mut session = Session::start(&home, Path::new("/"), json!({ "roots": { "listChanged": true } }));
    // Requests sent before the client answers wait for it; the rest do not.
    session.ask(5, "tools/call", json!({ "name": "memory_map", "arguments": {} }));
    session.ask(6, "ping", json!({}));
    let question = session.read();
    assert_eq!(question["method"], "roots/list");
    assert_eq!(session.read()["id"], 6);
    let uri = |path: &Path| json!({ "uri": format!("file://{}", path.display()).replace(' ', "%20") });
    session.write(json!({ "jsonrpc": "2.0", "id": question["id"], "result": {
        "roots": [{ "uri": "file:///" }, uri(&plain), uri(&shop)],
    } }));
    let (map, failed) = read_tool(&session.read());
    assert!(!failed && map.contains("tea_shop.rs"), "{map}");
    assert_eq!(registered(&home), std::slice::from_ref(&shop));
    let (map, _) = session.tool("memory_map", json!({ "project": plain }));
    assert!(map.contains("plain.rs"), "{map}");

    session.write(json!({ "jsonrpc": "2.0", "method": "notifications/roots/list_changed" }));
    session.give_roots(&[&blog]);
    let (map, _) = session.tool("memory_map", json!({}));
    assert!(map.contains("blog.rs"), "{map}");
}

#[test]
fn a_client_that_never_answers_does_not_block_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let root = project(dir.path(), "shop", true);
    let mut session = Session::start(&home, Path::new("/"), json!({ "roots": {} }));
    session.ask(5, "tools/call", json!({ "name": "memory_map", "arguments": {} }));
    let question = session.read();
    let (help, failed) = read_tool(&session.read());
    assert!(failed && help.contains("\"project\""), "{help}");
    // Its answer still counts when it comes late.
    session.write(json!({ "jsonrpc": "2.0", "id": question["id"], "result": {
        "roots": [{ "uri": format!("file://{}", root.display()) }],
    } }));
    assert_eq!(session.read()["method"], "notifications/tools/list_changed");
    assert!(!session.tool("memory_map", json!({})).1);
}
