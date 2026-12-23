use crate::script;
use serde_json::json;
use store::{Notice, registry::Project};

/// The page only names a few of them.
const LISTED: usize = 200;

/// Shows a notice. The page answers `notice_seen` with the same id, which names the project too.
pub fn notice(project: &Project, notice: &Notice) -> String {
    let mut paths = notice.paths();
    paths.truncate(LISTED);
    let shown = json!({
        "id": format!("{}:{}", project.id, notice.id),
        "project": project.id,
        "kind": notice.kind,
        "paths": paths,
        "text": notice.text(),
    });
    format!("window.memorieNotice?.({});", script(&shown))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{Command, parse};

    #[test]
    fn the_page_can_answer_with_the_id_it_got() {
        let project = Project {
            id: "0123456789abcdef".into(),
            root: "/p".into(),
            name: "p".into(),
            last_opened: 0,
        };
        let removed = Notice {
            id: 7,
            ts: 0,
            kind: "removed".into(),
            removed: vec!["src/</script>.ts".into()],
            moved: Vec::new(),
            restored: Vec::new(),
        };
        let shown = notice(&project, &removed);
        assert!(shown.contains(r#""id":"0123456789abcdef:7""#) && !shown.contains("</script>"));
        assert_eq!(
            parse(r#"{"cmd":"notice_seen","id":"0123456789abcdef:7"}"#),
            Some(Command::NoticeSeen { project: project.id, notice: 7 })
        );
    }
}
