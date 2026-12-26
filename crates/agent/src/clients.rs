//! The agents that can use Memorie, known or not.

use crate::{
    Agent,
    connect::{
        self as hooks, add_server, command_line, is_tracked, keep_out_of_git, mcp_args, read, read_json,
        remove, remove_server, save_or_remove, server, settings_text, shell_quote, show_to_git, stays_inside,
        write,
    },
};
use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    env, fs, iter,
    path::{Path, PathBuf},
};
use store::Store;

/// The id that turns on the file bridge.
pub(crate) const OTHER: &str = "other";
const BRIDGE: &str = ".memorie";
const BRIDGE_FILES: [&str; 4] =
    [".memorie/README.md", ".memorie/MAP.md", ".memorie/inbox/done", ".memorie/inbox/rejected"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    /// Memorie writes the project's own configuration.
    Project,
    /// The person copies the text from `manual`.
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Client {
    pub id: &'static str,
    pub name: &'static str,
    pub scope: Scope,
    /// Its program is on this computer.
    pub detected: bool,
}

/// How a client writes an MCP server.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Shape {
    /// `command` and `args`, with these extra fields.
    Json { key: &'static str, extra: &'static str },
    /// The program and its arguments in one list.
    JsonList,
    /// Written by the hooks connector.
    Toml,
    ContinueYaml,
    GooseYaml,
}

const PLAIN: Shape = Shape::Json { key: "mcpServers", extra: "{}" };
const STDIO: Shape = Shape::Json { key: "mcpServers", extra: r#"{"type":"stdio"}"# };

struct Known {
    id: &'static str,
    name: &'static str,
    /// Files the client accepts, the preferred one first. The user's own files start with `~`.
    files: &'static [&'static str],
    shape: Shape,
    /// What the person still has to do.
    next: &'static str,
    /// Programs, macOS applications and editor extensions that show it is installed.
    found_by: &'static [&'static str],
}

/// Checked against each product's documentation; the sources are in `docs/agents.md`.
#[rustfmt::skip]
const KNOWN: &[Known] = &[
    Known { id: "claude", name: "Claude Code", files: &[".mcp.json"], shape: PLAIN,
        next: "Open a new chat and approve the project's server if asked.", found_by: &["claude"] },
    Known { id: "claude-desktop", name: "Claude Desktop chats",
        files: &["~/Library/Application Support/Claude/claude_desktop_config.json"], shape: PLAIN,
        next: "Quit Claude and open it again.", found_by: &["Claude.app"] },
    Known { id: "codex", name: "Codex", files: &[".codex/config.toml"], shape: Shape::Toml,
        next: "Trust the project in Codex.", found_by: &["codex", "Codex.app"] },
    Known { id: "cursor", name: "Cursor", files: &[".cursor/mcp.json"], shape: STDIO,
        next: "Allow the tools when Cursor asks.", found_by: &["cursor", "cursor-agent", "Cursor.app"] },
    Known { id: "vscode", name: "VS Code Copilot", files: &[".mcp.json"], shape: STDIO,
        next: "Trust the server if VS Code asks.", found_by: &["code", "Visual Studio Code.app"] },
    Known { id: "copilot-cli", name: "Copilot CLI", files: &[".github/mcp.json"],
        shape: Shape::Json { key: "mcpServers", extra: r#"{"type":"local","tools":["*"]}"# },
        next: "Trust the folder in Copilot CLI.", found_by: &["copilot"] },
    Known { id: "gemini", name: "Gemini CLI", files: &[".gemini/settings.json"], shape: PLAIN,
        next: "Trust the folder in Gemini CLI.", found_by: &["gemini"] },
    Known { id: "opencode", name: "OpenCode",
        files: &["opencode.json", "opencode.jsonc", ".opencode/opencode.json", ".opencode/opencode.jsonc"],
        shape: Shape::JsonList, next: "Restart OpenCode.", found_by: &["opencode", "OpenCode.app"] },
    Known { id: "zed", name: "Zed", files: &[".zed/settings.json"],
        shape: Shape::Json { key: "context_servers", extra: "{}" },
        next: "Trust the worktree in Zed.", found_by: &["zed", "Zed.app"] },
    Known { id: "windsurf", name: "Windsurf (Devin Desktop)", files: &[".devin/mcp_config.json"], shape: PLAIN,
        next: "Allow the tools when asked. Older Windsurf versions may not read this file.",
        found_by: &["windsurf", "devin", "Windsurf.app", "Devin.app"] },
    Known { id: "cline", name: "Cline", files: &["~/.cline/data/settings/cline_mcp_settings.json"], shape: PLAIN,
        next: "", found_by: &["cline", "saoudrizwan.claude-dev-"] },
    Known { id: "roo", name: "Roo Code", files: &[".roo/mcp.json"], shape: PLAIN,
        next: "Allow the tools when Roo Code asks.", found_by: &["rooveterinaryinc.roo-cline-"] },
    Known { id: "kilo", name: "Kilo Code",
        files: &["kilo.json", "kilo.jsonc", ".kilo/kilo.json", ".kilo/kilo.jsonc"], shape: Shape::JsonList,
        next: "Allow the tools if Kilo Code asks.", found_by: &["kilo", "kilocode.kilo-code-"] },
    Known { id: "junie", name: "Junie", files: &[".junie/mcp/mcp.json"], shape: PLAIN,
        next: "Approve the server in /mcp if asked.", found_by: &["junie"] },
    Known { id: "amp", name: "Amp", files: &[".amp/settings.json", ".amp/settings.jsonc"],
        shape: Shape::Json { key: "amp.mcpServers", extra: "{}" },
        next: "Run: amp mcp approve memorie", found_by: &["amp"] },
    Known { id: "goose", name: "Goose", files: &["~/.config/goose/config.yaml"], shape: Shape::GooseYaml,
        next: "", found_by: &["goose", "Goose.app"] },
    Known { id: "qwen", name: "Qwen Code", files: &[".qwen/settings.json"], shape: PLAIN,
        next: "Trust the folder. If the server stays off, run: qwen mcp approve memorie", found_by: &["qwen"] },
    Known { id: "kiro", name: "Kiro", files: &[".kiro/settings/mcp.json"], shape: PLAIN,
        next: "Allow the tools when Kiro asks.", found_by: &["kiro", "kiro-cli", "Kiro.app"] },
    Known { id: "continue", name: "Continue", files: &[".continue/mcpServers/memorie.yaml"],
        shape: Shape::ContinueYaml, next: "Use agent mode in Continue.", found_by: &["cn", "continue.continue-"] },
    Known { id: "warp", name: "Warp", files: &[".warp/.mcp.json"], shape: PLAIN,
        next: "Turn the server on in each Warp session.", found_by: &["Warp.app"] },
    Known { id: "droid", name: "Factory Droid", files: &[".factory/mcp.json"], shape: STDIO,
        next: "Allow the tools when Droid asks.", found_by: &["droid"] },
    Known { id: "antigravity", name: "Antigravity", files: &[".agents/mcp_config.json"], shape: PLAIN,
        next: "Trust the workspace in Antigravity.", found_by: &["antigravity", "agy", "Antigravity.app"] },
];

impl Known {
    fn find(id: &str) -> Option<&'static Known> {
        KNOWN.iter().find(|known| known.id == id)
    }

    fn scope(&self) -> Scope {
        if self.files[0].starts_with('~') { Scope::Manual } else { Scope::Project }
    }

    /// The file with our entry, else the one the project already has, else the preferred one.
    fn file(&self, root: &Path) -> &'static str {
        let ours = |file: &&&str| is_connected(root, file, self.shape);
        let exists = |file: &&&str| root.join(file).exists();
        self.files.iter().find(ours).or_else(|| self.files.iter().find(exists)).unwrap_or(&self.files[0])
    }
}

impl Shape {
    fn key(self) -> &'static str {
        match self {
            Shape::Json { key, .. } => key,
            _ => "mcp",
        }
    }

    pub(crate) fn entry(self, program: &str, args: &[String]) -> Value {
        let mut entry = match self {
            Shape::Json { extra, .. } => serde_json::from_str(extra).unwrap_or_else(|_| json!({})),
            _ => {
                let command: Vec<&str> = [program].into_iter().chain(args.iter().map(String::as_str)).collect();
                return json!({"type": "local", "command": command, "enabled": true});
            }
        };
        entry["command"] = program.into();
        entry["args"] = args.into();
        entry
    }

    /// The whole text of a new file.
    pub(crate) fn text(self, program: &str, args: &[String]) -> String {
        // JSON strings and lists of strings are valid YAML and TOML.
        let (command, list) = (Value::from(program), Value::from(args));
        match self {
            Shape::Json { .. } | Shape::JsonList => {
                format!("{:#}\n", json!({self.key(): {"memorie": self.entry(program, args)}}))
            }
            Shape::Toml => format!("[mcp_servers.memorie]\ncommand = {command}\nargs = {list}\n"),
            Shape::ContinueYaml => format!(
                "name: Memorie\nversion: 0.0.1\nschema: v1\nmcpServers:\n  - name: memorie\n    type: stdio\n    \
                 command: {command}\n    args: {list}\n"
            ),
            Shape::GooseYaml => format!(
                "extensions:\n  memorie:\n    type: stdio\n    name: memorie\n    enabled: true\n    \
                 cmd: {command}\n    args: {list}\n    envs: {{}}\n    timeout: 300\n"
            ),
        }
    }
}

/// Every agent Memorie knows, and `other` for the rest.
pub fn clients() -> Vec<Client> {
    let programs = program_folders();
    let extensions = editor_extensions();
    let is_found = |mark: &&str| {
        if mark.ends_with('-') {
            return extensions.iter().any(|name| name.starts_with(mark));
        }
        if mark.ends_with(".app") {
            return cfg!(target_os = "macos")
                && (Path::new("/Applications").join(mark).is_dir()
                    || env::home_dir().is_some_and(|home| home.join("Applications").join(mark).is_dir()));
        }
        let endings: &[&str] = if cfg!(windows) { &[".exe", ".cmd"] } else { &[""] };
        programs.iter().any(|dir| endings.iter().any(|end| dir.join(format!("{mark}{end}")).is_file()))
    };
    KNOWN
        .iter()
        .map(|known| Client {
            id: known.id,
            name: known.name,
            scope: known.scope(),
            detected: known.found_by.iter().any(is_found) || known.id == "claude" && claude_in_desktop().is_some(),
        })
        .chain([Client { id: OTHER, name: "Any other agent", scope: Scope::Project, detected: false }])
        .collect()
}

/// Id and name of every known agent.
pub(crate) fn known_names() -> impl Iterator<Item = (&'static str, &'static str)> {
    KNOWN.iter().map(|known| (known.id, known.name))
}

pub(crate) fn shape(id: &str) -> Option<Shape> {
    Known::find(id).map(|known| known.shape)
}

/// Where a program is installed.
pub(crate) fn program(name: &str) -> Option<PathBuf> {
    let endings: &[&str] = if cfg!(windows) { &[".exe", ".cmd"] } else { &[""] };
    program_folders()
        .iter()
        .flat_map(|dir| endings.iter().map(move |end| dir.join(format!("{name}{end}"))))
        .find(|path| path.is_file())
        .or_else(|| if name == "claude" { claude_in_desktop() } else { None })
}

/// The Claude Code that Claude Desktop brings for its Code tab. Most people have no other. It is in a folder by
/// version, and in some versions in one more below.
fn claude_in_desktop() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let folders = |dir: &Path| fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path()).collect::<Vec<_>>();
    let mut versions = folders(&env::home_dir()?.join("Library/Application Support/Claude/claude-code"));
    versions.sort_by_key(|dir| dir.file_name().and_then(|name| update::version(name.to_str()?)));
    versions.iter().rev().find_map(|version| {
        iter::once(version.clone()).chain(folders(version))
            .flat_map(|dir| [dir.join("claude.app/Contents/MacOS/claude"), dir.join("claude")])
            .find(|path| path.is_file())
    })
}

/// `PATH` and the usual places, because an application starts with a short `PATH`.
fn program_folders() -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> =
        env::var_os("PATH").map(|path| env::split_paths(&path).collect()).unwrap_or_default();
    if cfg!(unix) {
        folders.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    }
    if let Some(home) = env::home_dir() {
        folders.extend([".local/bin", ".cargo/bin", ".bun/bin", ".npm-global/bin"].map(|dir| home.join(dir)));
    }
    folders
}

fn editor_extensions() -> Vec<String> {
    let Some(home) = env::home_dir() else { return Vec::new() };
    [".vscode/extensions", ".cursor/extensions"]
        .iter()
        .filter_map(|dir| fs::read_dir(home.join(dir)).ok())
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().to_lowercase())
        .collect()
}

/// Adds Memorie to the project's configuration for `client`. Returns the files it uses.
pub fn connect(root: &Path, client: impl AsRef<str>, exe: &Path) -> Result<Vec<PathBuf>> {
    let client = client.as_ref();
    if let Ok(agent) = client.parse::<Agent>() {
        return hooks::connect(root, agent, exe);
    }
    if client == OTHER {
        return open_bridge(root, &Store::open(root)?);
    }
    let Some(known) = Known::find(client).filter(|known| known.scope() == Scope::Project) else {
        bail!("Memorie cannot connect this agent for you.\n\n{}", manual(root, client, exe));
    };
    let file = known.file(root);
    write_server(root, file, known.shape, hooks::text(exe)?)
        .with_context(|| format!("{file} was not changed.\n\n{}", manual(root, client, exe)))?;
    Ok(vec![root.join(file)])
}

fn write_server(root: &Path, file: &str, shape: Shape, exe: &str) -> Result<()> {
    stays_inside(root, &[file])?;
    let (program, args) = command_line(root, file, exe)?;
    let content = if shape == Shape::ContinueYaml {
        if root.join(file).exists() && !is_connected(root, file, shape) {
            bail!("{file} belongs to something else");
        }
        shape.text(&program, &args)
    } else {
        let mut settings = read_json(&root.join(file))?;
        add_server(&mut settings, shape.key(), shape.entry(&program, &args))?;
        settings_text(root, file, &settings)?
    };
    keep_out_of_git(root, &[file])?;
    write(&root.join(file), &content)
}

/// Removes only what `connect` added.
pub fn disconnect(root: &Path, client: impl AsRef<str>) -> Result<()> {
    let client = client.as_ref();
    if let Ok(agent) = client.parse::<Agent>() {
        return hooks::disconnect(root, agent);
    }
    if client == OTHER {
        return close_bridge(root, &Store::open(root)?);
    }
    let Some(known) = Known::find(client).filter(|known| known.scope() == Scope::Project) else {
        bail!("'{client}' was connected by hand; remove 'memorie' from its MCP servers");
    };
    for file in known.files.iter().filter(|file| is_connected(root, file, known.shape)) {
        stays_inside(root, &[file])?;
        let path = root.join(file);
        if known.shape == Shape::ContinueYaml {
            remove(root, &path)?;
        } else {
            let mut settings = read_json(&path)?;
            if client == "vscode" && hooks::status(root, Agent::Claude) {
                // Claude Code still uses the entry.
                if let Some(entry) = settings["mcpServers"]["memorie"].as_object_mut() {
                    entry.shift_remove("type");
                }
                return save_or_remove(root, file, &settings);
            }
            remove_server(&mut settings, known.shape.key());
            save_or_remove(root, file, &settings)?;
        }
        show_to_git(root, &[file])?;
    }
    Ok(())
}

pub fn status(root: &Path, client: impl AsRef<str>) -> bool {
    let client = client.as_ref();
    if let Ok(agent) = client.parse::<Agent>() {
        return hooks::status(root, agent);
    }
    if client == OTHER {
        return root.join(BRIDGE).join("inbox").is_dir()
            && atlas::files_allowed_in(root);
    }
    Known::find(client)
        .filter(|known| known.scope() == Scope::Project)
        .is_some_and(|known| known.files.iter().any(|file| is_connected(root, file, known.shape)))
}

fn is_connected(root: &Path, file: &str, shape: Shape) -> bool {
    let path = root.join(file);
    if shape == Shape::ContinueYaml {
        return read(&path).ok().flatten().is_some_and(|text| text.starts_with("name: Memorie\n"));
    }
    let Ok(settings) = read_json(&path) else { return false };
    // Claude Code shares its file with VS Code, whose entry has a type.
    server(&settings, shape.key()).is_some_and(|entry| shape != STDIO || entry["type"] == "stdio")
}

/// What to tell the person after `connect`: what stays out of Git and what the agent will ask.
pub fn after_connect(root: &Path, client: impl AsRef<str>) -> String {
    let client = client.as_ref();
    if client == OTHER {
        return format!("{BRIDGE}/ is kept out of Git on this computer.");
    }
    let Some(known) = Known::find(client) else { return String::new() };
    if known.scope() == Scope::Manual {
        return String::new();
    }
    let file = known.file(root);
    if is_tracked(root, file) {
        format!("{file} is in Git, so it runs 'memorie' by name: the program must be on your PATH. {}", known.next)
    } else {
        format!("{file} holds this computer's paths, so Memorie keeps it out of Git. {}", known.next)
    }
}

/// What to copy to connect an agent by hand.
pub fn manual(root: &Path, client: impl AsRef<str>, exe: &Path) -> String {
    let client = client.as_ref();
    let (program, folder) = (exe.to_string_lossy(), root.to_string_lossy());
    let args = mcp_args(&folder);
    if let Some(known) = Known::find(client) {
        let mut text = format!(
            "Add this to {} for {}, keeping what the file already has:\n\n{}",
            known.files[0],
            known.name,
            known.shape.text(&program, &args)
        );
        if known.scope() == Scope::Manual {
            text += "\nThat file is for your whole account, so every chat would read this project's memory. \
                     To use it only here, paste this into the chat instead:\n\n";
            text += &message(&program, &folder);
        }
        return text;
    }
    let name = if client == OTHER { "your agent" } else { client };
    format!("Paste this into {name}:\n\n{}", message(&program, &folder))
}

/// Works in an agent with MCP, with a shell, or with only files.
fn message(program: &str, root: &str) -> String {
    let command = shell_quote(program);
    let folder = shell_quote(root);
    let server = json!({"mcpServers": {"memorie": {"command": program, "args": mcp_args(root)}}});
    format!(
        "This project has a shared memory called Memorie. Use the first way you support:\n\
         1. MCP: add this local server, then call memory_map first.\n{server}\n\
         2. Shell: run `{command} guide --project {folder}` and then `{command} map --project {folder}`.\n\
         3. Files: read .memorie/README.md and .memorie/MAP.md in the project, if they exist.\n\
         Look there before exploring the project, and save what you learn."
    )
}

// File bridge

fn open_bridge(root: &Path, store: &Store) -> Result<Vec<PathBuf>> {
    stays_inside(root, &BRIDGE_FILES)?;
    keep_out_of_git(root, &[".memorie/"])?;
    let folder = root.join(BRIDGE);
    let is_new = !folder.exists();
    let inbox = folder.join("inbox");
    fs::create_dir_all(&inbox)?;
    let was_on = atlas::files_allowed(store);
    if !was_on && fs::read_dir(&inbox)?.next().is_some() {
        bail!("{BRIDGE}/inbox came with files Memorie did not ask for; check and delete them, then connect again");
    }
    atlas::allow_files(store, true)?;
    if let Err(error) = atlas::publish(store) {
        if is_new {
            close_bridge(root, store)?;
        }
        return Err(error);
    }
    Ok(vec![folder])
}

/// Saves what agents left in the inbox, then removes the folder. Files that are not ours stay.
fn close_bridge(root: &Path, store: &Store) -> Result<()> {
    stays_inside(root, &BRIDGE_FILES)?;
    atlas::ingest(store)?;
    for path in BRIDGE_FILES.map(|file| root.join(file)) {
        if path.is_dir() {
            fs::remove_dir_all(path)?;
        } else if path.exists() {
            fs::remove_file(path)?;
        }
    }
    let folder = root.join(BRIDGE);
    let _ = fs::remove_dir(folder.join("inbox"));
    let _ = fs::remove_dir(&folder);
    if folder.exists() {
        bail!("{BRIDGE}/ still has files that were not saved; wait a moment or delete them, then try again");
    }
    atlas::allow_files(store, false)?;
    show_to_git(root, &[".memorie/"])
}

#[cfg(test)]
#[path = "clients_tests.rs"]
mod tests;
