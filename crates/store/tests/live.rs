use store::{Move, NewPurpose, Store};

#[test]
fn a_version_2_memory_gains_live_files_and_keeps_its_data() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("memory/memory.db");
    let store = Store::open_at(&db, dir.path()).unwrap();
    let purpose = NewPurpose {
        subject: "project".into(),
        purpose: "A shop".into(),
        author: "claude".into(),
        ..Default::default()
    };
    store.set_purpose(&purpose).unwrap();
    store
        .conn
        .execute_batch(
            "DROP TABLE gone; DROP TABLE notices; DROP INDEX files_hash; PRAGMA user_version = 2;",
        )
        .unwrap();
    drop(store);
    let store = Store::open_at(&db, dir.path()).unwrap();
    assert_eq!(store.purposes().unwrap()[0].purpose, "A shop");
    assert!(store.notices_pending().unwrap().is_empty());
}

#[test]
fn changes_close_together_make_one_notice_that_is_seen_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_at(&dir.path().join("memory/memory.db"), dir.path()).unwrap();
    store.add_notice(&["a".into()], &[], &[]).unwrap();
    let first = store.notices_pending().unwrap().remove(0);
    store.add_notice(&["b".into()], &[], &[]).unwrap();
    let pending = store.notices_pending().unwrap();
    assert_eq!((pending.len(), pending[0].id, pending[0].paths()), (1, first.id, vec!["a", "b"]));
    assert_eq!(pending[0].text(), "2 files left the map");
    store.notice_seen(first.id).unwrap();
    store.add_notice(&["c".into()], &[], &[]).unwrap();
    assert_eq!(store.notices_pending().unwrap()[0].paths(), ["c"]);
}

#[test]
fn a_moved_file_is_not_also_reported_as_removed() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_at(&dir.path().join("memory/memory.db"), dir.path()).unwrap();
    let step = Move { from: "a".into(), to: "lib/a".into() };
    store.add_notice(&[], std::slice::from_ref(&step), &[]).unwrap();
    // A second watcher of the same project reports the old place a moment later.
    store.add_notice(&["a".into()], &[], &[]).unwrap();
    let pending = store.notices_pending().unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!((pending[0].kind.as_str(), pending[0].removed.len()), ("moved", 0));
    assert_eq!(pending[0].moved, [step]);
}
