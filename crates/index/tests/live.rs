use std::{fs, path::Path, time::Duration};
use store::{FlowStep, Move, NewError, NewFlow, NewNote, NewPurpose, NewRelation, Store};

const BUDGET: Duration = Duration::from_secs(20);

fn write(store: &Store, path: &str, text: &str) {
    let path = store.root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn sync(store: &Store) -> index::SyncReport {
    index::sync(store, BUDGET).unwrap()
}

fn purpose(store: &Store, subject: &str) {
    let new = NewPurpose {
        subject: subject.into(),
        purpose: format!("What {subject} is for"),
        author: "claude".into(),
        ..Default::default()
    };
    store.set_purpose(&new).unwrap();
}

/// A project where src/pay.rs is known in every way.
fn project() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("project");
    fs::create_dir(&root).unwrap();
    let store = Store::open_at(&dir.path().join("memory/memory.db"), &root).unwrap();
    write(&store, "src/pay.rs", "pub fn pay() {}\n");
    write(&store, "main.rs", "mod x; // src/pay.rs\nuse pay;\n");
    write(&store, "readme.md", "See [pay](src/pay.rs)\n");
    sync(&store);
    for subject in ["project", "folder:src", "file:src/pay.rs", "file:main.rs"] {
        purpose(&store, subject);
    }
    store.index_purposes("src/pay.rs").unwrap();
    store.index_purposes("main.rs").unwrap();
    let error = NewError {
        fingerprint: "e1".into(),
        message: "cannot charge".into(),
        path: Some("src/pay.rs".into()),
        line: Some(1),
        command: "cargo test".into(),
    };
    store.record_error(&error).unwrap();
    let link = NewRelation {
        src: "main.rs".into(),
        dst: "src/pay.rs".into(),
        kind: "uses".into(),
        why: "It charges".into(),
        author: "codex".into(),
    };
    store.set_relation(&link).unwrap();
    let step = |path: &str| FlowStep { path: path.into(), does: "work".into() };
    let flow = NewFlow {
        name: "Buy".into(),
        steps: vec![step("main.rs"), step("src/pay.rs")],
        author: "claude".into(),
        ..Default::default()
    };
    store.set_flow(&flow).unwrap();
    note(&store, "Only pay knows", &["src/pay.rs"]);
    note(&store, "Both know", &["src/pay.rs", "main.rs"]);
    store.record_edit("s", "claude", "src/pay.rs", Some("first version")).unwrap();
    (dir, store)
}

fn note(store: &Store, text: &str, files: &[&str]) -> i64 {
    let note = NewNote {
        kind: "finding".into(),
        text: text.into(),
        author: "claude".into(),
        files: files.iter().map(|path| path.to_string()).collect(),
        ..Default::default()
    };
    store.add_note(&note).unwrap()
}

/// All that is visible, without what the scan alone produces.
fn known(store: &Store) -> String {
    let chunks: Vec<String> = store
        .conn
        .prepare("SELECT kind || ref || COALESCE(path, '') || body FROM chunks ORDER BY 1")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    format!(
        "{:?}{:?}{:?}{:?}{:?}{:?}{:?}{chunks:?}",
        store.errors(None).unwrap(),
        store.purposes().unwrap(),
        store.relations().unwrap(),
        store.flows().unwrap(),
        store.notes(None).unwrap(),
        store.links().unwrap(),
        store.file("src/pay.rs").unwrap().map(|file| (file.edits, file.last_author, file.last_change)),
    )
}

#[test]
fn a_deleted_file_leaves_every_view_and_comes_back_whole() {
    let (_dir, store) = project();
    let before = known(&store);
    fs::remove_dir_all(store.root.join("src")).unwrap();
    assert_eq!(sync(&store).removed_paths, ["src/pay.rs"]);

    let exported = store::export(&store).unwrap();
    assert!(store.index_chunk("file", "src", Some("src"), "What", None, "What").is_ok());
    let left: i64 = store
        .conn
        .query_row("SELECT count(*) FROM chunks WHERE path LIKE 'src%'", [], |row| row.get(0))
        .unwrap();
    assert_eq!(left, 0, "nothing about it can be found, even if a purpose is offered again");
    for part in ["links", "purposes", "relations", "errors"] {
        assert!(!exported[part].to_string().contains("src/"), "{part}: {}", exported[part]);
    }
    assert!(store.file("src/pay.rs").unwrap().is_none());
    assert_eq!(store.flows().unwrap()[0].steps.len(), 1);
    assert_eq!(store.notes(None).unwrap().len(), 1);
    assert_eq!(store.notes(None).unwrap()[0].files.len(), 1);
    assert!(store.purpose("folder:src").unwrap().is_none());
    assert!(store.purpose("file:src/pay.rs").unwrap().is_none());
    let notices = store.notices_pending().unwrap();
    assert_eq!((notices.len(), notices[0].text()), (1, "src/pay.rs left the map".into()));
    assert!(store.notice_seen(notices[0].id).unwrap());
    assert!(sync(&store).removed_paths.is_empty());
    assert!(store.notices_pending().unwrap().is_empty());

    write(&store, "src/pay.rs", "pub fn pay() {}\n");
    assert_eq!(sync(&store).restored, ["src/pay.rs"]);
    assert_eq!(known(&store), before);
    assert_eq!(store.notices_pending().unwrap()[0].kind, "restored");
}

#[test]
fn a_file_back_with_other_content_keeps_its_knowledge_marked_old() {
    let (_dir, store) = project();
    fs::remove_file(store.root.join("src/pay.rs")).unwrap();
    sync(&store);
    write(&store, "src/pay.rs", "pub fn pay_twice() {}\n");
    assert_eq!(sync(&store).restored, ["src/pay.rs"]);
    assert!(store.purpose("file:src/pay.rs").unwrap().unwrap().may_be_old);
    assert!(store.notes(None).unwrap().iter().all(|note| note.status == "stale"));
    assert_eq!(store.file("src/pay.rs").unwrap().unwrap().edits, 1);
    assert!(store.notices_pending().unwrap().is_empty(), "it was back before anyone read it left");
}

#[test]
fn a_moved_folder_keeps_its_knowledge() {
    let (_dir, store) = project();
    fs::create_dir(store.root.join("lib")).unwrap();
    fs::rename(store.root.join("src"), store.root.join("lib/money")).unwrap();
    let report = sync(&store);
    assert_eq!(report.moved, [Move { from: "src/pay.rs".into(), to: "lib/money/pay.rs".into() }]);
    assert!(report.removed_paths.is_empty() && report.restored.is_empty());
    let purpose = store.purpose("file:lib/money/pay.rs").unwrap().unwrap();
    assert!(!purpose.may_be_old);
    assert!(store.purpose("folder:lib/money").unwrap().is_some());
    assert_eq!(store.relations().unwrap()[0].dst, "lib/money/pay.rs");
    assert_eq!(store.flows().unwrap()[0].steps[1].path, "lib/money/pay.rs");
    assert!(store.notes(None).unwrap().iter().all(|note| note.status == "current" && !note.files.is_empty()));
    assert_eq!(store.file("lib/money/pay.rs").unwrap().unwrap().edits, 1);
    assert_eq!(store.notices_pending().unwrap().len(), 1);
    assert!(!known(&store).contains("\"src/pay.rs\""));
    let mut found = store.conn.prepare("SELECT ref FROM chunks WHERE line_start IS NULL AND ref LIKE ?1").unwrap();
    assert!(found.exists(["lib/money"]).unwrap() && found.exists(["lib/money/pay.rs"]).unwrap());
    assert!(!found.exists(["src%"]).unwrap());
}

#[test]
fn a_single_synced_file_moves_too() {
    let (_dir, store) = project();
    fs::rename(store.root.join("src/pay.rs"), store.root.join("pay.rs")).unwrap();
    index::sync_file(&store, Path::new("pay.rs")).unwrap();
    assert!(store.purpose("file:pay.rs").unwrap().is_some());
    assert!(store.file("src/pay.rs").unwrap().is_none());
}

#[test]
fn a_missing_or_empty_root_wipes_nothing() {
    let (_dir, store) = project();
    let before = known(&store);
    let away = store.root.with_file_name("away");
    fs::rename(&store.root, &away).unwrap();
    assert!(!sync(&store).complete);
    index::sync_file(&store, Path::new("main.rs")).unwrap();
    fs::create_dir(&store.root).unwrap();
    assert!(!sync(&store).complete);
    assert_eq!(known(&store), before);
    fs::remove_dir(&store.root).unwrap();
    fs::rename(&away, &store.root).unwrap();
    assert!(sync(&store).complete);
    assert_eq!(known(&store), before);
    assert!(store.notices_pending().unwrap().is_empty());
}

#[test]
fn a_note_about_a_deletion_stays_visible() {
    let (_dir, store) = project();
    fs::remove_file(store.root.join("src/pay.rs")).unwrap();
    sync(&store);
    std::thread::sleep(Duration::from_millis(5));
    let id = note(&store, "pay was removed on purpose", &["src/pay.rs"]);
    assert!(store.note(id).unwrap().is_some());
}

#[test]
fn a_file_renamed_only_in_case_keeps_its_knowledge() {
    let (_dir, store) = project();
    fs::rename(store.root.join("src/pay.rs"), store.root.join("src/Pay.rs")).unwrap();
    assert_eq!(sync(&store).moved.len(), 1);
    assert!(store.purpose("file:src/Pay.rs").unwrap().is_some());
}

#[test]
fn an_ignored_file_leaves_without_a_notice() {
    let (_dir, store) = project();
    write(&store, ".gitignore", "src/\n");
    let report = sync(&store);
    assert_eq!((report.removed, report.removed_paths.len()), (1, 0));
    assert!(store.purpose("file:src/pay.rs").unwrap().is_none());
    assert!(store.notices_pending().unwrap().is_empty());
}
