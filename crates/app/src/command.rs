//! Messages the page sends to the app. Nothing in them is trusted.

use serde::Deserialize;
use serde_json::Value;
use store::registry::Project;

const MAX_MESSAGE: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Ready,
    /// The text that connects an agent, by itself or by hand.
    Copy { agent: String, manual: bool },
    /// The person pressed Connect for these. Only the ones that can be set up from here.
    Connect { agents: Vec<String> },
    /// The person chose light or dark.
    Theme { dark: bool },
    /// Quit and open the version that took the place of this one.
    Restart,
    Visible(bool),
    /// The card that connects an agent is on screen.
    Connecting(bool),
    Forget { project: String },
    NoticeSeen { project: String, notice: i64 },
    NoteStatus { project: String, note: i64, status: String },
    /// Reported only while the app checks itself.
    PageError(String),
    Checked(Value),
}

#[derive(Deserialize)]
struct Message {
    cmd: String,
    project: Option<String>,
    agent: Option<String>,
    agents: Option<Vec<String>>,
    note: Option<Value>,
    id: Option<String>,
    status: Option<String>,
    on: Option<bool>,
    mode: Option<String>,
    text: Option<String>,
    result: Option<Value>,
}

/// `None` when the message is not one the page can send.
pub fn parse(body: &str) -> Option<Command> {
    if body.len() > MAX_MESSAGE {
        return None;
    }
    let message: Message = serde_json::from_str(body).ok()?;
    let project = message.project.filter(|id| is_project_id(id));
    let agent = message.agent.filter(|id| is_agent_id(id));
    Some(match message.cmd.as_str() {
        "ready" => Command::Ready,
        "copy" => Command::Copy {
            agent: agent?,
            manual: match message.mode?.as_str() {
                "auto" => false,
                "manual" => true,
                _ => return None,
            },
        },
        "connect" => Command::Connect {
            agents: message.agents.filter(|ids| match &ids[..] {
                [one] => is_claude(one),
                [one, two] => is_claude(one) && is_claude(two) && one != two,
                _ => false,
            })?,
        },
        "theme" => Command::Theme { dark: message.on? },
        "restart" => Command::Restart,
        "visible" => Command::Visible(message.on?),
        "connecting" => Command::Connecting(message.on?),
        "forget" => Command::Forget { project: project? },
        "notice_seen" => {
            let id = message.id?;
            let (project, notice) = id.split_once(':')?;
            Command::NoticeSeen {
                project: Some(project).filter(|id| is_project_id(id))?.to_owned(),
                notice: notice.parse().ok()?,
            }
        }
        "note_status" => Command::NoteStatus {
            project: project?,
            note: match message.note? {
                Value::String(id) => id.parse().ok()?,
                id => id.as_i64()?,
            },
            status: message
                .status
                .filter(|s| ["current", "stale", "superseded"].contains(&s.as_str()))?,
        },
        "page_error" => Command::PageError(message.text?),
        "checked" => Command::Checked(message.result?),
        _ => return None,
    })
}

pub(crate) fn is_project_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_claude(id: &str) -> bool {
    matches!(id, "claude" | "claude-desktop")
}

fn is_agent_id(id: &str) -> bool {
    (1..=40).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Only projects in the list can be used, whatever id the page sends.
pub fn known(id: &str) -> anyhow::Result<Project> {
    let project = registered(id)?;
    anyhow::ensure!(project.root.is_dir(), "The folder of {} is not there now", project.name);
    Ok(project)
}

/// Like `known`, but its folder may be missing.
pub fn registered(id: &str) -> anyhow::Result<Project> {
    store::registry::list()?
        .into_iter()
        .find(|project| project.id == id)
        .ok_or_else(|| anyhow::anyhow!("that project is no longer here"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_what_the_page_sends() {
        assert_eq!(parse(r#"{"cmd":"ready"}"#), Some(Command::Ready));
        assert_eq!(parse(r#"{"cmd":"connecting","on":true}"#), Some(Command::Connecting(true)));
        assert_eq!(parse(r#"{"cmd":"restart"}"#), Some(Command::Restart));
        assert_eq!(parse(r#"{"cmd":"theme","on":true}"#), Some(Command::Theme { dark: true }));
        assert_eq!(
            parse(r#"{"cmd":"note_status","project":"0123456789abcdef","note":"7","status":"stale"}"#),
            Some(Command::NoteStatus {
                project: "0123456789abcdef".into(),
                note: 7,
                status: "stale".into()
            })
        );
        assert_eq!(
            parse(r#"{"cmd":"notice_seen","id":"0123456789abcdef:12"}"#),
            Some(Command::NoticeSeen { project: "0123456789abcdef".into(), notice: 12 })
        );
        for (mode, manual) in [("auto", false), ("manual", true)] {
            assert_eq!(
                parse(&format!(r#"{{"cmd":"copy","agent":"copilot-cli","mode":"{mode}"}}"#)),
                Some(Command::Copy { agent: "copilot-cli".into(), manual })
            );
        }
        assert_eq!(
            parse(r#"{"cmd":"connect","agents":["claude","claude-desktop"]}"#),
            Some(Command::Connect { agents: vec!["claude".into(), "claude-desktop".into()] })
        );
        assert_eq!(
            parse(r#"{"cmd":"forget","project":"0123456789abcdef"}"#),
            Some(Command::Forget { project: "0123456789abcdef".into() })
        );
    }

    #[test]
    fn rejects_everything_else() {
        for body in [
            r#"{"cmd":"connect"}"#,
            r#"{"cmd":"connect","agents":[]}"#,
            r#"{"cmd":"connect","agents":["cursor"]}"#,
            r#"{"cmd":"connect","agents":["claude","claude"]}"#,
            "",
            "[]",
            r#"{"cmd":"run"}"#,
            r#"{"cmd":"open_folder"}"#,
            r#"{"cmd":"connecting"}"#,
            r#"{"cmd":"theme","on":"blue"}"#,
            r#"{"cmd":"copy"}"#,
            r#"{"cmd":"copy","agent":"codex"}"#,
            r#"{"cmd":"copy","agent":"codex","mode":"/etc/passwd"}"#,
            r#"{"cmd":"copy","agent":"../x","mode":"auto"}"#,
            r#"{"cmd":"forget"}"#,
            r#"{"cmd":"forget","project":"../../../abcdef"}"#,
            r#"{"cmd":"notice_seen","id":"12"}"#,
            r#"{"cmd":"notice_seen","id":"../..:12"}"#,
            r#"{"cmd":"note_status","project":"0123456789abcdef","note":"1 OR 1","status":"stale"}"#,
            r#"{"cmd":"note_status","project":"0123456789abcdef","note":1,"status":"deleted"}"#,
        ] {
            assert_eq!(parse(body), None, "{body}");
        }
        assert_eq!(parse(&format!(r#"{{"cmd":"ready","text":"{}"}}"#, "x".repeat(5000))), None);
    }
}
