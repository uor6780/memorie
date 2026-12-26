use serde::{Deserialize, Serialize};

/// All timestamps are Unix time in milliseconds. All paths are relative to the root, with '/'.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Note {
    pub id: i64,
    /// decision, finding, failed_attempt or todo.
    pub kind: String,
    pub text: String,
    pub why: Option<String>,
    pub keywords: Vec<String>,
    pub evidence: Option<String>,
    pub author: String,
    pub session: Option<String>,
    pub ts: i64,
    /// current, stale or superseded.
    pub status: String,
    pub verified: bool,
    pub files: Vec<NoteFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NoteFile {
    pub path: String,
    /// Hash of the file when the note was written; empty if it was not indexed yet.
    pub hash: String,
}

#[derive(Debug, Clone, Default)]
pub struct NewNote {
    pub kind: String,
    pub text: String,
    pub why: Option<String>,
    pub keywords: Vec<String>,
    pub evidence: Option<String>,
    pub author: String,
    pub session: Option<String>,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ErrorRow {
    pub id: i64,
    pub fingerprint: String,
    pub message: String,
    pub path: Option<String>,
    pub line: Option<i64>,
    pub command: String,
    pub first_ts: i64,
    pub last_ts: i64,
    pub seen: i64,
    /// open or closed.
    pub status: String,
    /// Times it came back after being closed.
    pub reopened: i64,
}

#[derive(Debug, Clone, Default)]
pub struct NewError {
    pub fingerprint: String,
    pub message: String,
    pub path: Option<String>,
    pub line: Option<i64>,
    pub command: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorChange {
    New,
    StillOpen,
    Reopened,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct FileRow {
    pub path: String,
    pub hash: String,
    pub size: i64,
    pub mtime: i64,
    pub tokens: i64,
    pub summary: String,
    pub edits: i64,
    pub last_author: Option<String>,
    pub last_change_ts: Option<i64>,
    pub last_change: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Event {
    pub id: i64,
    pub session: String,
    pub agent: String,
    pub ts: i64,
    /// prompt, reply or tool.
    pub kind: String,
    pub tool: Option<String>,
    pub path: Option<String>,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, Default)]
pub struct NewEvent {
    pub session: String,
    pub agent: String,
    pub kind: String,
    pub tool: Option<String>,
    pub path: Option<String>,
    pub title: String,
    pub body: String,
}

/// What the person asked or the agent answered, whole and as it was said, with secrets removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Words {
    pub event: i64,
    pub session: String,
    pub agent: String,
    pub ts: i64,
    /// False for the last reply of a turn.
    pub by_person: bool,
    pub text: String,
}

/// A chat in which something was said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Talk {
    pub session: String,
    pub last_ts: i64,
    pub words: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Session {
    pub id: String,
    pub agent: String,
    pub started: i64,
    pub last_seen: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Stats {
    pub files: i64,
    pub tokens: i64,
    pub links: i64,
    pub notes: i64,
    pub stale_notes: i64,
    pub open_errors: i64,
    pub closed_errors: i64,
    pub sessions: i64,
    pub events: i64,
    /// Characters before and after condensing. Text Memorie adds counts as 0 in and n out.
    pub chars_in: i64,
    pub chars_out: i64,
}

/// What the project, a folder or a file is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Purpose {
    /// `project`, `folder:<path>` or `file:<path>`.
    pub subject: String,
    pub purpose: String,
    pub keywords: Vec<String>,
    pub author: String,
    pub ts: i64,
    /// Hash of the file when it was described; empty for folders and files not indexed yet.
    pub hash: String,
    /// The file changed or disappeared after it was described.
    pub may_be_old: bool,
    /// Found by Memorie in the files themselves: their own words, which no agent or person gave as a description.
    pub automatic: bool,
}

#[derive(Debug, Clone, Default)]
pub struct NewPurpose {
    pub subject: String,
    pub purpose: String,
    pub keywords: Vec<String>,
    pub author: String,
}

/// Why two files or folders are connected. Links found in the code itself are in `Store::links`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Relation {
    pub id: i64,
    pub src: String,
    pub dst: String,
    /// One of `RELATION_KINDS`.
    pub kind: String,
    pub why: String,
    pub author: String,
    pub ts: i64,
}

#[derive(Debug, Clone, Default)]
pub struct NewRelation {
    pub src: String,
    pub dst: String,
    pub kind: String,
    pub why: String,
    pub author: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowStep {
    pub path: String,
    pub does: String,
}

/// Something the project does, step by step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Flow {
    pub id: i64,
    pub name: String,
    pub steps: Vec<FlowStep>,
    pub why: Option<String>,
    pub author: String,
    pub ts: i64,
}

#[derive(Debug, Clone, Default)]
pub struct NewFlow {
    pub name: String,
    pub steps: Vec<FlowStep>,
    pub why: Option<String>,
    pub author: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Move {
    pub from: String,
    pub to: String,
}

/// What Memorie did by itself when files left, moved or came back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Notice {
    pub id: i64,
    pub ts: i64,
    /// removed, moved or restored: the most important of what happened.
    pub kind: String,
    pub removed: Vec<String>,
    pub moved: Vec<Move>,
    pub restored: Vec<String>,
}
