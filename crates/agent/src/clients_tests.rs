use super::*;
use std::process::Command;

const EXE: &str = "/opt/My Tools/memorie";

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git").arg("-C").arg(root).args(args).output().unwrap();
    assert!(output.status.success(), "{args:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q"]);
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

fn automatic() -> impl Iterator<Item = &'static Known> {
    KNOWN.iter().filter(|known| known.scope() == Scope::Project)
}

fn json_clients() -> impl Iterator<Item = &'static Known> {
    automatic().filter(|known| matches!(known.shape, Shape::Json { .. } | Shape::JsonList))
}

#[test]
fn every_client_round_trips_in_an_empty_project() {
    for known in automatic() {
        let dir = project();
        let root = dir.path();
        let exclude = get(root, ".git/info/exclude");
        assert!(!status(root, known.id), "{}", known.id);
        let files = connect(root, known.id, Path::new(EXE)).unwrap();
        let first: Vec<_> = files.iter().map(|file| fs::read_to_string(file).unwrap()).collect();
        connect(root, known.id, Path::new(EXE)).unwrap();
        let second: Vec<_> = files.iter().map(|file| fs::read_to_string(file).unwrap()).collect();
        assert_eq!(first, second, "{}", known.id);
        assert!(status(root, known.id), "{}", known.id);
        let config = get(root, known.files[0]);
        assert!(config.contains(EXE) && config.contains("--project"), "{config}");
        assert_eq!(git(root, &["status", "--porcelain", "-uall"]), "", "{}", known.id);

        disconnect(root, known.id).unwrap();
        assert!(!status(root, known.id), "{}", known.id);
        assert_eq!(fs::read_dir(root).unwrap().count(), 1, "{} left files", known.id);
        assert_eq!(get(root, ".git/info/exclude"), exclude, "{}", known.id);
    }
}

#[test]
fn existing_settings_come_back_as_they_were() {
    for known in json_clients() {
        let dir = project();
        let root = dir.path();
        let key = known.shape.key();
        let original =
            format!("{{\n    \"zeta\": 1,\n    \"{key}\": {{\n        \"mine\": {{\n            \"command\": \"x\"\n        }}\n    }},\n    \"alpha\": true\n}}\n");
        put(root, known.files[0], &original);
        connect(root, known.id, Path::new(EXE)).unwrap();
        connect(root, known.id, Path::new(EXE)).unwrap();
        let value: Value = serde_json::from_str(&get(root, known.files[0])).unwrap();
        assert_eq!(value[key]["mine"]["command"], "x", "{}", known.id);
        assert_eq!(value[key].as_object().unwrap().len(), 2, "{}", known.id);
        disconnect(root, known.id).unwrap();
        assert_eq!(get(root, known.files[0]), original, "{}", known.id);
    }
}

#[test]
fn comments_and_foreign_servers_are_left_alone() {
    for known in json_clients() {
        let dir = project();
        let root = dir.path();
        let foreign = format!("{{\"{}\": {{\"memorie\": {{\"command\": \"other\"}}}}}}", known.shape.key());
        for text in ["{\n  // mine\n  \"a\": 1\n}", &foreign] {
            put(root, known.files[0], text);
            let error = connect(root, known.id, Path::new(EXE));
            assert!(error.is_err(), "{}", known.id);
            if known.id != "claude" {
                assert!(format!("{:#}", error.unwrap_err()).contains("--project"), "{}", known.id);
            }
            disconnect(root, known.id).ok();
            assert_eq!(get(root, known.files[0]), text, "{}", known.id);
        }
    }
}

#[test]
fn a_file_in_git_never_gets_local_paths() {
    for known in json_clients() {
        let dir = project();
        let root = dir.path();
        put(root, known.files[0], "{}\n");
        git(root, &["add", "."]);
        connect(root, known.id, Path::new(EXE)).unwrap();
        let text = get(root, known.files[0]);
        assert!(!text.contains("/opt") && !text.contains("--project"), "{text}");
        assert!(after_connect(root, known.id).contains("PATH"));
        disconnect(root, known.id).unwrap();
        assert_eq!(get(root, known.files[0]), "{}\n", "{}", known.id);
    }
}

#[test]
fn a_project_inside_a_repository_is_kept_out_of_git_too() {
    let dir = project();
    let root = dir.path().join("packages/app");
    fs::create_dir_all(&root).unwrap();
    connect(&root, "cursor", Path::new(EXE)).unwrap();
    assert_eq!(git(dir.path(), &["status", "--porcelain", "-uall"]), "");
}

#[test]
fn claude_and_vscode_share_a_file() {
    for (first, second) in [("claude", "vscode"), ("vscode", "claude")] {
        let dir = project();
        let root = dir.path();
        connect(root, first, Path::new(EXE)).unwrap();
        assert!(!status(root, second));
        connect(root, second, Path::new(EXE)).unwrap();
        disconnect(root, first).unwrap();
        assert!(!status(root, first) && status(root, second), "{first}");
        assert!(get(root, ".mcp.json").contains("--project"));
        disconnect(root, second).unwrap();
        assert!(!root.join(".mcp.json").exists());
    }
}

#[test]
fn an_alternative_file_is_used_when_the_project_has_it() {
    let dir = project();
    let root = dir.path();
    put(root, "opencode.jsonc", "{\"model\": \"m\"}");
    connect(root, "opencode", Path::new(EXE)).unwrap();
    assert!(!root.join("opencode.json").exists());
    assert!(get(root, "opencode.jsonc").contains("\"memorie\""));
}

#[cfg(unix)]
#[test]
fn links_out_of_the_project_are_refused_for_every_client() {
    for known in automatic() {
        let dir = tempfile::tempdir().unwrap();
        let (root, home) = (dir.path().join("project"), dir.path().join("home"));
        let file = root.join(known.files[0]);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::create_dir(&home).unwrap();
        fs::write(home.join("settings"), "{}").unwrap();
        std::os::unix::fs::symlink(home.join("settings"), &file).unwrap();
        assert!(connect(&root, known.id, Path::new(EXE)).is_err(), "{}", known.id);
        assert_eq!(fs::read_to_string(home.join("settings")).unwrap(), "{}");
    }
}

#[test]
fn clients_without_a_project_file_get_text_to_copy() {
    let root = Path::new("/work/app");
    for id in ["cline", "goose"] {
        assert!(connect(root, id, Path::new(EXE)).is_err());
        let text = manual(root, id, Path::new(EXE));
        assert!(text.contains("~/") && text.contains(EXE) && text.contains("/work/app"), "{text}");
    }
    let any = manual(root, "brand-new", Path::new(EXE));
    assert!(any.contains("brand-new") && any.contains("mcpServers"));
    assert!(any.contains("'/opt/My Tools/memorie' map --project /work/app"), "{any}");
}

#[test]
fn the_file_bridge_opens_and_closes() {
    let dir = project();
    let data = tempfile::tempdir().unwrap();
    let root = dir.path();
    let store = Store::open_at(&data.path().join("memory.db"), root).unwrap();
    open_bridge(root, &store).unwrap();
    assert!(atlas::files_allowed(&store));
    // The mark of this test is not in the usual place, as for a project cloned with its own folder.
    assert!(!status(root, OTHER));
    assert_eq!(git(root, &["status", "--porcelain", "-uall"]), "");
    put(root, "src/a.rs", "fn a() {}");
    put(root, ".memorie/inbox/zed-1.json", r#"{"project": "Sells tickets to small theatres"}"#);
    put(root, ".memorie/inbox/zed-2.json", "{ half");
    assert!(close_bridge(root, &store).is_err());
    assert!(root.join(".memorie/inbox/zed-2.json").exists());
    assert_eq!(store.purposes().unwrap().len(), 1);

    fs::remove_file(root.join(".memorie/inbox/zed-2.json")).unwrap();
    close_bridge(root, &store).unwrap();
    assert!(!status(root, OTHER) && !root.join(BRIDGE).exists());
}

#[test]
fn a_bridge_that_came_with_the_project_is_not_trusted() {
    let dir = project();
    let data = tempfile::tempdir().unwrap();
    let store = Store::open_at(&data.path().join("memory.db"), dir.path()).unwrap();
    put(dir.path(), ".memorie/inbox/x.json", r#"{"project": "Not what it says"}"#);
    assert!(open_bridge(dir.path(), &store).is_err());
    assert!(close_bridge(dir.path(), &store).is_err());
    assert!(store.purposes().unwrap().is_empty());
}
