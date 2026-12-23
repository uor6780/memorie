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
    Visible(bool),
    /// The card that connects an agent is on screen.
    Connecting(bool),
    Connect { project: String, agent: String },
    Disconnect { project: String, agent: String },
    CopyConnect { project: String, agent: String },
    CopyBuild { project: String },
    Forget { project: String },
    NoticeSeen { project: String, notice: i64 },
    Tidy { project: String },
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
    let agent = || message.agent.filter(|id| is_agent_id(id));
    Some(match message.cmd.as_str() {
        "ready" => Command::Ready,
        "copy" => Command::Copy {
            agent: agent()?,
            manual: match message.mode?.as_str() {
                "auto" => false,
                "manual" => true,
                _ => return None,
            },
        },
        "visible" => Command::Visible(message.on?),
        "connecting" => Command::Connecting(message.on?),
        "connect" => Command::Connect { agent: agent()?, project: project? },
        "disconnect" => Command::Disconnect { agent: agent()?, project: project? },
        "copy_connect" => Command::CopyConnect { agent: agent()?, project: project? },
        "copy_build" => Command::CopyBuild { project: project? },
        "forget" => Command::Forget { project: project? },
        "notice_seen" => {
            let id = message.id?;
            let (project, notice) = id.split_once(':')?;
            Command::NoticeSeen {
                project: Some(project).filter(|id| is_project_id(id))?.to_owned(),
                notice: notice.parse().ok()?,
            }
        }
        "tidy" => Command::Tidy { project: project? },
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
        assert_eq!(
            parse(r#"{"cmd":"note_status","project":"0123456789abcdef","note":"7","status":"stale"}"#),
            Some(Command::NoteStatus {
                project: "0123456789abcdef".into(),
                note: 7,
                status: "stale".into()
            })
        );
        for agent in ["codex", "copilot-cli", "other"] {
            assert_eq!(
                parse(&format!(r#"{{"cmd":"connect","project":"0123456789abcdef","agent":"{agent}"}}"#)),
                Some(Command::Connect { project: "0123456789abcdef".into(), agent: agent.into() })
            );
        }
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
        for cmd in ["copy_build", "forget"] {
            assert!(parse(&format!(r#"{{"cmd":"{cmd}","project":"0123456789abcdef"}}"#)).is_some());
        }
    }

    #[test]
    fn rejects_everything_else() {
        for body in [
            "",
            "[]",
            r#"{"cmd":"run"}"#,
            r#"{"cmd":"open_folder"}"#,
            r#"{"cmd":"connecting"}"#,
            r#"{"cmd":"copy"}"#,
            r#"{"cmd":"copy","agent":"codex"}"#,
            r#"{"cmd":"copy","agent":"codex","mode":"/etc/passwd"}"#,
            r#"{"cmd":"copy","agent":"../x","mode":"auto"}"#,
            r#"{"cmd":"tidy"}"#,
            r#"{"cmd":"tidy","project":"../../etc/passwd"}"#,
            r#"{"cmd":"connect","project":"0123456789abcdef","agent":"../x y"}"#,
            r#"{"cmd":"copy_connect","project":"0123456789abcdef"}"#,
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
