//! Reads the tool calls of both agents into one shape.

use crate::Agent;
use serde_json::Value;

/// One file an agent is changing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    /// Full text of the file, when the call writes it whole.
    pub content: Option<String>,
    /// The change as lines starting with '-' and '+'.
    pub diff: String,
}

impl Change {
    /// Short description for the file's history, such as `+4 -1 lines`.
    pub fn label(&self) -> String {
        let count = |sign| self.diff.lines().filter(|line| line.starts_with(sign)).count();
        if self.content.is_some() {
            format!("wrote {} lines", count('+'))
        } else {
            format!("+{} -{} lines", count('+'), count('-'))
        }
    }
}

/// Files changed by a call, or an empty list when it is not an editing tool.
pub fn changes(tool: &str, input: &Value) -> Vec<Change> {
    let text = |key: &str| input[key].as_str().unwrap_or_default();
    if tool == "apply_patch" {
        let patch = ["command", "input", "patch"].iter().find_map(|key| input[key].as_str());
        return patch.or(input.as_str()).map(patch_changes).unwrap_or_default();
    }
    let path = [text("file_path"), text("notebook_path")]
        .into_iter()
        .find(|path| !path.is_empty());
    let Some(path) = path else { return Vec::new() };
    let (content, diff) = match tool {
        "Write" => (Some(text("content").to_owned()), signed('+', text("content"))),
        "Edit" => (None, signed('-', text("old_string")) + &signed('+', text("new_string"))),
        "MultiEdit" => {
            let edits = input["edits"].as_array().map(Vec::as_slice).unwrap_or_default();
            let diff = edits
                .iter()
                .map(|edit| {
                    signed('-', edit["old_string"].as_str().unwrap_or_default())
                        + &signed('+', edit["new_string"].as_str().unwrap_or_default())
                })
                .collect();
            (None, diff)
        }
        "NotebookEdit" => (None, signed('+', text("new_source"))),
        _ => return Vec::new(),
    };
    vec![Change { path: path.to_owned(), content, diff }]
}

fn signed(sign: char, text: &str) -> String {
    text.lines().map(|line| format!("{sign}{line}\n")).collect()
}

fn patch_changes(patch: &str) -> Vec<Change> {
    let mut found: Vec<Change> = Vec::new();
    for line in patch.lines() {
        let header = |name: &str| line.strip_prefix(name).map(|path| path.trim().to_owned());
        if let Some(path) = header("*** Add File: ") {
            found.push(Change { path, content: Some(String::new()), diff: String::new() });
        } else if let Some(path) =
            header("*** Update File: ").or_else(|| header("*** Delete File: "))
        {
            found.push(Change { path, content: None, diff: String::new() });
        } else if let Some(path) = header("*** Move to: ") {
            let diff = found.last().map(|from| from.diff.clone()).unwrap_or_default();
            found.push(Change { path, content: None, diff });
        } else if let Some(change) = found.last_mut()
            && line.starts_with(['+', '-'])
        {
            change.diff.push_str(line);
            change.diff.push('\n');
            if let Some(content) = &mut change.content {
                content.push_str(&line[1..]);
                content.push('\n');
            }
        }
    }
    found
}

/// The result of a shell command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub text: String,
    /// Known only when the agent says it and the shell cannot have hidden a failure.
    pub ok: Option<bool>,
}

pub fn output(agent: Agent, command: &str, response: &Value) -> Option<Output> {
    if agent == Agent::Codex {
        let text = match response {
            Value::String(text) => text.clone(),
            Value::Object(fields) => fields.get("output")?.as_str()?.to_owned(),
            _ => return None,
        };
        return Some(Output { text, ok: None });
    }
    if response["isImage"] == true {
        return None;
    }
    let stdout = response["stdout"].as_str()?;
    let stderr = response["stderr"].as_str().unwrap_or_default();
    let text = match (stdout.is_empty(), stderr.is_empty()) {
        (_, true) => stdout.to_owned(),
        (true, false) => stderr.to_owned(),
        (false, false) => format!("{}\n{stderr}", stdout.trim_end_matches('\n')),
    };
    let unsure = response["interrupted"] == true
        || response["backgroundTaskId"].is_string()
        || response["returnCodeInterpretation"].is_string()
        || if digest::is_check(command) { !digest::proves_success(command) } else { hides_failure(command) };
    Some(Output { text, ok: (!unsure).then_some(true) })
}

/// True when the exit code may belong to another command, as in `make test | tail`.
fn hides_failure(command: &str) -> bool {
    let command = command.trim();
    command.contains(['|', ';', '\n']) || command.ends_with('&') || command.contains(" & ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_a_patch_with_several_files() {
        let patch = "*** Begin Patch\n*** Add File: docs/a.md\n+# A\n+text\n*** Update File: src/b.rs\n\
                     *** Move to: src/c.rs\n@@\n-old\n+new\n*** Delete File: d.txt\n*** End Patch";
        let found = changes("apply_patch", &json!({ "command": patch }));
        let paths: Vec<_> = found.iter().map(|change| change.path.as_str()).collect();
        assert_eq!(paths, ["docs/a.md", "src/b.rs", "src/c.rs", "d.txt"]);
        assert_eq!(found[0].content.as_deref(), Some("# A\ntext\n"));
        assert_eq!(found[2].label(), "+1 -1 lines");
    }

    #[test]
    fn trusts_success_only_when_the_shell_cannot_hide_a_failure() {
        let response = json!({"stdout": "a\n", "stderr": "b", "interrupted": false});
        let run = |command| output(Agent::Claude, command, &response).unwrap();
        assert_eq!(run("cargo test"), Output { text: "a\nb".into(), ok: Some(true) });
        assert_eq!(run("cd web; cargo test\n").ok, Some(true));
        for hidden in ["cargo test 2>&1 | tail -5", "cargo test; ls", "ls || cargo test", "cargo test &", "ls; ls"] {
            assert_eq!(run(hidden).ok, None, "{hidden}");
        }
        assert_eq!(output(Agent::Codex, "ls", &json!("x")).unwrap().ok, None);
    }
}
