//! What the person copies to connect each agent: one line for the agent itself, or the global server.

use crate::{
    clients::{OTHER, Shape, clients, shape},
    connect::shell_quote,
    join::command,
    path::command_name,
};
use serde::Serialize;
use serde_json::json;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConnectOption {
    pub id: &'static str,
    pub name: &'static str,
    /// Its program is on this computer.
    pub detected: bool,
    /// It has the server for every project.
    pub installed: bool,
    /// What to paste into the agent: a short message with the command on a line of its own, or the command alone
    /// for a terminal. Empty when it can only be set up by hand.
    pub auto: String,
    pub manual: Manual,
}

/// One server for every project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Manual {
    pub kind: Kind,
    pub text: String,
    /// Where settings go.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Command,
    Settings,
}

/// Every known agent, those on this computer first, and `other` last.
pub fn connect_options(launcher: &Path) -> Vec<ConnectOption> {
    let typed = command_name();
    let mut options: Vec<_> = clients()
        .into_iter()
        .map(|client| {
            let name = if client.id == OTHER { String::new() } else { format!(" {}", client.id) };
            ConnectOption {
                id: client.id,
                name: client.name,
                detected: client.detected,
                installed: crate::installed(client.id),
                auto: match client.id {
                    id if by_hand(id) => String::new(),
                    OTHER | "warp" => format!("{typed} install{name}"),
                    id => message(id, client.name, &typed),
                },
                manual: manual(client.id, launcher, &typed),
            }
        })
        .collect();
    options.sort_by_key(|option| (option.id == OTHER, !option.detected));
    options
}

/// Said by the person, so that the agent knows what the command is and that they want it.
fn message(id: &str, name: &str, typed: &str) -> String {
    let changes = match id {
        "claude" | "claude-desktop" => {
            "It adds a local MCP server, skills, hooks and two subagents to Claude Code, and has long chats compacted \
             earlier. If I have Claude Desktop, its chats get the server too."
                .to_owned()
        }
        "codex" => "It adds a local MCP server, skills and hooks to Codex.".to_owned(),
        _ => format!("It adds a local MCP server and skills to {name}."),
    };
    format!(
        "I have just installed Memorie, a free app that gives all my agents one memory of my projects, so that new \
         chats carry on where the last one stopped and need fewer tokens. Please connect it by running this command:\n\n\
         {typed} install {id}\n\n\
         {changes} It changes only settings of my account, no project. `{typed} uninstall {id}` undoes it.\n\n\
         Then tell me in one line if it went well."
    )
}

/// Their account settings have no confirmed file that is safe to edit.
pub(crate) fn by_hand(id: &str) -> bool {
    matches!(id, "roo" | "continue")
}

/// The launcher in a shell, with `~` for the home folder.
pub(crate) fn typed(launcher: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| launcher.strip_prefix(home).ok()) {
        Some(rest) if cfg!(unix) => format!("~/{}", shell_quote(&rest.to_string_lossy())),
        _ => command(launcher),
    }
}

fn manual(id: &str, launcher: &Path, typed: &str) -> Manual {
    if let Some(text) = official_command(id, launcher, typed) {
        return Manual { kind: Kind::Command, text, file: None };
    }
    // Agents start the program without a shell, so `~` would not work in their settings.
    let program = launcher.to_string_lossy();
    let args = ["mcp".to_owned()];
    let text = match id {
        // This file has its own header already.
        "continue" => format!(
            "mcpServers:\n  - name: memorie\n    type: stdio\n    command: {}\n    args: [\"mcp\"]\n",
            json!(program)
        ),
        "vscode" => format!("{:#}\n", json!({"servers": {"memorie": {
            "type": "stdio", "command": program, "args": args,
        }}})),
        _ => shape(id)
            .unwrap_or(Shape::Json { key: "mcpServers", extra: "{}" })
            .text(&program, &args),
    };
    Manual { kind: Kind::Settings, text, file: user_file(id) }
}

/// The agent's own command for a server in the user's account. The sources are in `docs/agents.md`.
fn official_command(id: &str, launcher: &Path, typed: &str) -> Option<String> {
    let add = match id {
        "claude" => "claude mcp add --scope user memorie --",
        "codex" => "codex mcp add memorie --",
        "gemini" => "gemini mcp add --scope user memorie",
        "qwen" => "qwen mcp add --scope user memorie",
        "copilot-cli" => "copilot mcp add memorie --",
        "opencode" => "opencode mcp add memorie --global --",
        "amp" => "amp mcp add memorie --",
        "cline" => "cline mcp add memorie --yes --",
        "antigravity" => "agy mcp add memorie --",
        // Quotes inside an argument differ between the shells of Windows.
        "vscode" if cfg!(unix) => {
            let server = json!({"name": "memorie", "command": launcher.to_string_lossy(), "args": ["mcp"]});
            return Some(format!("code --add-mcp {}", shell_quote(&server.to_string())));
        }
        // Droid splits the text at its spaces.
        "droid" => {
            if typed != "memorie" {
                return None;
            }
            return Some("droid mcp add memorie \"memorie mcp\"".to_owned());
        }
        _ => return None,
    };
    Some(format!("{add} {typed} mcp"))
}

/// The settings of the whole account.
fn user_file(id: &str) -> Option<&'static str> {
    Some(match id {
        "claude-desktop" => "~/Library/Application Support/Claude/claude_desktop_config.json",
        "vscode" => "mcp.json",
        "cursor" => "~/.cursor/mcp.json",
        "zed" if cfg!(windows) => "settings.json",
        "zed" => "~/.config/zed/settings.json",
        "windsurf" if cfg!(windows) => "mcp_config.json",
        "windsurf" => "~/.config/devin/mcp_config.json",
        "roo" => "mcp_settings.json",
        "kilo" => "~/.config/kilo/kilo.jsonc",
        "junie" => "~/.junie/mcp/mcp.json",
        "goose" if cfg!(windows) => "config.yaml",
        "goose" => "~/.config/goose/config.yaml",
        "kiro" => "~/.kiro/settings/mcp.json",
        "continue" => "~/.continue/config.yaml",
        "warp" => "~/.warp/.mcp.json",
        "droid" => "~/.factory/mcp.json",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find_client;
    use serde_json::Value;
    use std::env;

    #[test]
    fn the_command_is_on_a_line_of_its_own() {
        let launcher = env::home_dir().unwrap().join(".memorie/bin/memorie");
        let options = connect_options(&launcher);
        assert_eq!(options.len(), clients().len());
        let (other, known) = options.split_last().unwrap();
        assert_eq!(other.id, OTHER);
        assert!(known.is_sorted_by_key(|option| !option.detected));
        let command = command_name();
        assert_eq!(other.auto, format!("{command} install"));
        for option in known {
            let line = format!("{command} install {}", option.id);
            let is_there = option.auto.lines().filter(|found| *found == line).count() == 1;
            assert_eq!(is_there, !by_hand(option.id), "{}", option.auto);
            assert_eq!(option.auto.is_empty(), by_hand(option.id));
            assert_eq!(option.auto == line, option.id == "warp");
            assert!(option.auto.len() < 800, "{}", option.auto.len());
            assert_eq!(find_client(option.id), Some(option.id));
        }
        for option in &options {
            assert!(!option.auto.contains("://") && !option.manual.text.contains("://"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_shell_expands_the_home_folder() {
        let home = Path::new("/home/ana maria");
        assert_eq!(typed(&home.join(".memorie/bin/memorie"), Some(home)), "~/.memorie/bin/memorie");
        assert_eq!(typed(&home.join("it's/memorie"), Some(home)), r"~/'it'\''s/memorie'");
        assert_eq!(typed(Path::new("/x y/memorie"), Some(home)), "'/x y/memorie'");
    }

    /// What each official command receives after the shell has read it.
    #[cfg(unix)]
    #[test]
    fn official_commands_receive_every_word() {
        let path = "/a b/L'\u{e9}t\u{e9} \"x\" $HOME/memorie";
        for client in clients() {
            let Some(text) = official_command(client.id, Path::new(path), "memorie") else { continue };
            assert!(!text.contains('\n'));
            let output = std::process::Command::new("sh")
                .args(["-c", &format!("show() {{ printf '%s\\n' \"$@\"; }}; show {text}")])
                .output()
                .unwrap();
            let words = String::from_utf8(output.stdout).unwrap();
            let words: Vec<_> = words.lines().collect();
            match client.id {
                // An application, so it has no shell PATH.
                "vscode" => {
                    let server: Value = serde_json::from_str(words[2]).unwrap();
                    assert_eq!(server, json!({"name": "memorie", "command": path, "args": ["mcp"]}));
                }
                "droid" => assert_eq!(words[4], "memorie mcp"),
                _ => assert_eq!(words[words.len() - 2..], ["memorie", "mcp"], "{text}"),
            }
        }
        assert_eq!(
            official_command("claude", Path::new(path), "memorie").unwrap(),
            "claude mcp add --scope user memorie -- memorie mcp"
        );
    }

    #[test]
    fn settings_survive_odd_paths() {
        let path = "/a b/L'\u{e9}t\u{e9} \"x\"/memorie";
        for option in connect_options(Path::new(path)) {
            if option.manual.kind != Kind::Settings {
                continue;
            }
            let (id, text) = (option.id, &option.manual.text);
            assert_eq!(option.manual.file.is_none(), id == OTHER, "{id}");
            if ["goose", "continue"].contains(&id) {
                let value = |keys: [&str; 2]| -> Value {
                    let line = text.lines().find_map(|line| {
                        keys.iter().find_map(|key| line.trim().strip_prefix(key))
                    });
                    serde_json::from_str(line.unwrap()).unwrap()
                };
                assert_eq!(value(["command: ", "cmd: "]), path);
                assert_eq!(value(["args: ", "args: "]), json!(["mcp"]));
                continue;
            }
            let settings: Value = serde_json::from_str(text).unwrap();
            let servers = settings.as_object().unwrap().values().next().unwrap();
            let entry = &servers["memorie"];
            if entry["command"].is_array() {
                assert_eq!(entry["command"], json!([path, "mcp"]), "{id}");
            } else {
                assert_eq!((&entry["command"], &entry["args"]), (&json!(path), &json!(["mcp"])), "{id}");
            }
        }
    }
}
