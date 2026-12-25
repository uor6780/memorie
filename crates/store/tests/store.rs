use std::{fs, path::Path, thread};
use store::{
    ErrorChange, FlowStep, NewError, NewEvent, NewFlow, NewNote, NewPurpose, NewRelation, Store,
};
use tempfile::TempDir;

fn open() -> (TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("project");
    fs::create_dir(&root).unwrap();
    let store = Store::open_at(&dir.path().join("data/memory.db"), &root).unwrap();
    (dir, store)
}

fn matches(store: &Store, query: &str) -> i64 {
    store
        .conn
        .query_row(
            "SELECT COUNT(*) FROM chunks_fts JOIN chunks ON chunks.id = chunks_fts.rowid
             WHERE chunks_fts MATCH ?1",
            [query],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn notes_are_saved_once_and_searchable() {
    let (_dir, store) = open();
    let note = NewNote {
        kind: "decision".into(),
        text: "Use café tables".into(),
        keywords: vec!["billing".into()],
        author: "claude".into(),
        files: vec!["src/invoiceTable.ts".into()],
        ..NewNote::default()
    };
    let id = store.add_note(&note).unwrap();
    assert_eq!(store.add_note(&note).unwrap(), id);
    for why in ["they are small", "another reason"] {
        assert_eq!(store.add_note(&NewNote { why: Some(why.into()), ..note.clone() }).unwrap(), id);
        assert_eq!(store.note(id).unwrap().unwrap().why.as_deref(), Some("they are small"));
    }
    let notes = store.notes_for_path("src/invoiceTable.ts").unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].keywords, ["billing"]);
    for query in ["cafe", "billing", "path_terms:table", "path_terms:invoicetable"] {
        assert_eq!(matches(&store, query), 1, "{query}");
    }
    assert!(store.note_set_status(id, "superseded").unwrap());
    assert!(store.note_set_status(id, "wrong").is_err());
    assert!(store.notes(Some("current")).unwrap().is_empty());
    let fix = store.add_note(&NewNote { kind: "fix".into(), text: "a repair".into(), ..note.clone() }).unwrap();
    assert_eq!(store.note(fix).unwrap().unwrap().kind, "finding");
    assert!(store.add_note(&NewNote { kind: "other".into(), ..note }).is_err());
}

#[test]
fn errors_reopen() {
    let (_dir, store) = open();
    let error = NewError {
        fingerprint: "f".into(),
        message: "mismatched types".into(),
        command: "cargo test".into(),
        ..NewError::default()
    };
    let (row, change) = store.record_error(&error).unwrap();
    assert_eq!(change, ErrorChange::New);
    assert!(store.close_error(row.id).unwrap());
    let (row, change) = store.record_error(&error).unwrap();
    assert_eq!((change, row.seen, row.reopened), (ErrorChange::Reopened, 2, 1));
    assert!(!store.reopen_error(row.id).unwrap() && store.close_error(row.id).unwrap());
    assert!(store.reopen_error(row.id).unwrap());
    assert_eq!(store.open_errors().unwrap()[0].reopened, 1);
    assert_eq!(store.open_errors().unwrap().len(), 1);
    assert_eq!(matches(&store, "mismatched"), 1);
}

#[test]
fn scans_keep_the_edit_history() {
    let (_dir, store) = open();
    store.record_edit("s", "codex", "a.rs", Some("Added a")).unwrap();
    store
        .upsert_file(&store::FileRow { path: "a.rs".into(), hash: "h".into(), ..Default::default() })
        .unwrap();
    let file = store.file("a.rs").unwrap().unwrap();
    assert_eq!((file.edits, file.hash.as_str()), (1, "h"));
    assert_eq!(file.last_author.as_deref(), Some("codex"));
    store.index_chunk("file", "a.rs", Some("a.rs"), "a", Some(1), "needle").unwrap();
    store.remove_file("a.rs").unwrap();
    assert_eq!(matches(&store, "needle"), 0);
}

#[test]
fn events_keep_the_original_and_items_are_sent_once() {
    let (_dir, store) = open();
    store.touch_session("s", "claude").unwrap();
    let id = store
        .add_event(&NewEvent {
            session: "s".into(),
            agent: "claude".into(),
            kind: "tool".into(),
            title: "cargo test".into(),
            body: "x".repeat(5000),
            ..NewEvent::default()
        })
        .unwrap();
    assert_eq!(store.event(id).unwrap().unwrap().body.len(), 5000);
    assert_eq!(store::export(&store).unwrap()["events"][0]["body"].as_str().unwrap().len(), 400);
    assert!(store.mark_sent("s", "note:1").unwrap());
    assert!(!store.mark_sent("s", "note:1").unwrap());
    store.clear_sent("s").unwrap();
    assert!(!store.was_sent("s", "note:1").unwrap());
    assert!(store.pass_gate("s", "t").unwrap());
    assert!(!store.pass_gate("s", "t").unwrap());
}

#[test]
fn failed_work_is_rolled_back() {
    let (_dir, store) = open();
    let result: anyhow::Result<()> = store.atomic(|| {
        store.index_chunk("file", "a", None, "a", None, "needle")?;
        anyhow::bail!("stop")
    });
    assert!(result.is_err());
    assert_eq!(matches(&store, "needle"), 0);
}

#[test]
fn paths_outside_the_project_are_rejected() {
    let (dir, store) = open();
    let raw_root = dir.path().join("project");
    assert_eq!(store.rel_path(&raw_root.join("src/new.rs")).as_deref(), Some("src/new.rs"));
    assert_eq!(store.rel_path(Path::new("./src/../a.rs")).as_deref(), Some("a.rs"));
    assert_eq!(store.rel_path(Path::new("../a.rs")), None);
    assert_eq!(store.rel_path(&dir.path().join("a.rs")), None);
}

#[test]
fn many_processes_can_create_and_write_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("memory.db");
    thread::scope(|scope| {
        for writer in 0..8 {
            let (db, root) = (&db, dir.path());
            scope.spawn(move || {
                let store = Store::open_at(db, root).unwrap();
                for turn in 0..20 {
                    store.record_edit(&writer.to_string(), "claude", "a.rs", None).unwrap();
                    store.mark_sent("s", &format!("{writer}-{turn}")).unwrap();
                }
            });
        }
    });
    let store = Store::open_at(&db, dir.path()).unwrap();
    assert_eq!(store.file("a.rs").unwrap().unwrap().edits, 160);
}

#[cfg(unix)]
#[test]
fn memory_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, _store) = open();
    let mode = |path: &str| fs::metadata(dir.path().join(path)).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode("data"), 0o700);
    assert_eq!(mode("data/memory.db"), 0o600);
    assert_eq!(mode("data/memory.db-wal"), 0o600);
}

#[cfg(unix)]
#[test]
fn links_out_of_the_project_are_not_part_of_it() {
    use std::os::unix::fs::symlink;
    let (dir, store) = open();
    let outside = dir.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("a.md"), "private").unwrap();
    fs::create_dir(store.root.join("docs")).unwrap();
    fs::write(store.root.join("docs/b.md"), "text").unwrap();
    symlink(&outside, store.root.join("away")).unwrap();
    symlink(outside.join("a.md"), store.root.join("a.md")).unwrap();
    symlink(store.root.join("docs"), store.root.join("alias")).unwrap();
    for path in ["away/a.md", "away/new.md", "a.md"] {
        assert_eq!(store.rel_path(Path::new(path)), None, "{path}");
        assert_eq!(store.rel_path(&store.root.join(path)), None, "{path}");
    }
    assert_eq!(store.rel_path(Path::new("alias/b.md")).as_deref(), Some("docs/b.md"));
}

#[test]
fn files_made_for_secrets_leave_no_content() {
    let (_dir, store) = open();
    let save = |path: &str| {
        let id = store
            .add_event(&NewEvent {
                session: "s".into(),
                agent: "claude".into(),
                kind: "tool".into(),
                path: Some(path.into()),
                body: "+LICENSE_SEED=plainvalue".into(),
                ..NewEvent::default()
            })
            .unwrap();
        store.event(id).unwrap().unwrap().body
    };
    for path in [".env", "api/.env.local", "prod.tfvars", "certs/server.PEM", "id_rsa", "secrets.yaml", "secrets.prod.yaml", ".envrc",
        "terraform.tfstate.backup"] {
        assert!(!save(path).contains("plainvalue"), "{path}");
    }
    for path in [".env.example", "src/environment.ts", "id_generator.rs", "src/key.rs", "secrets.test.ts"] {
        assert!(save(path).contains("plainvalue"), "{path}");
    }
}

fn describe(store: &Store, subject: &str, purpose: &str, author: &str) -> bool {
    store
        .set_purpose(&NewPurpose {
            subject: subject.into(),
            purpose: purpose.into(),
            keywords: vec!["login".into(), "token".into()],
            author: author.into(),
        })
        .unwrap()
}

#[test]
fn purposes_are_flagged_when_their_file_changes() {
    let (_dir, store) = open();
    let set_hash = |hash: &str| {
        store
            .conn
            .execute("INSERT OR REPLACE INTO files (path, hash) VALUES ('src/auth.rs', ?1)", [hash])
            .unwrap();
    };
    set_hash("one");
    assert!(describe(&store, "file:src/auth.rs", "Checks logins", "gemini"));
    assert!(!describe(&store, "file:src/auth.rs", "Checks logins", "codex"));
    let read = || store.purpose("file:src/auth.rs").unwrap().unwrap();
    assert_eq!((read().author.as_str(), read().may_be_old), ("gemini", false));
    assert_eq!(read().keywords, ["login", "token"]);

    set_hash("two");
    assert!(read().may_be_old);
    assert!(describe(&store, "file:src/auth.rs", "Checks logins", "codex"));
    assert_eq!((read().author.as_str(), read().may_be_old), ("codex", false));
    store.conn.execute("DELETE FROM files", []).unwrap();
    assert!(read().may_be_old);

    assert!(describe(&store, "folder:src", "The server", "you"));
    assert!(describe(&store, "project", "A shop", "you"));
    let subjects: Vec<_> = store.purposes().unwrap().into_iter().map(|p| p.subject).collect();
    assert_eq!(subjects, ["file:src/auth.rs", "folder:src", "project"]);
    for subject in ["", "file:", "src/auth.rs"] {
        let new = NewPurpose { subject: subject.into(), purpose: "x".into(), ..Default::default() };
        assert!(store.set_purpose(&new).is_err(), "{subject}");
    }
}

#[test]
fn relations_and_flows_are_saved_once() {
    let (_dir, store) = open();
    let mut link = NewRelation {
        src: "tests/auth.rs".into(),
        dst: "src/auth.rs".into(),
        kind: "tests".into(),
        why: "covers expiry".into(),
        author: "cursor".into(),
    };
    assert!(store.set_relation(&link).unwrap());
    assert!(!store.set_relation(&link).unwrap());
    let id = store.relations().unwrap()[0].id;
    link.why = "covers expiry and renewal".into();
    assert!(store.set_relation(&link).unwrap());
    let saved = store.relations().unwrap();
    assert_eq!((saved.len(), saved[0].id, &saved[0].why), (1, id, &link.why));
    link.kind = "likes".into();
    assert!(store.set_relation(&link).is_err());

    let step = |path: &str| FlowStep { path: path.into(), does: "works".into() };
    let mut flow = NewFlow {
        name: "sign in".into(),
        steps: vec![step("a.rs"), step("b.rs")],
        why: None,
        author: "claude".into(),
    };
    assert!(store.set_flow(&flow).unwrap());
    assert!(!store.set_flow(&flow).unwrap());
    flow.steps.pop();
    assert!(store.set_flow(&flow).unwrap());
    let saved = store.flows().unwrap();
    assert_eq!((saved.len(), &saved[0].steps), (1, &flow.steps));

    let data = store::export(&store).unwrap();
    assert_eq!(data["flows"][0]["steps"][0]["path"], "a.rs");
    assert_eq!(data["relations"][0]["kind"], "tests");
    assert_eq!(data["purposes"].as_array().unwrap().len(), 0);
}

#[test]
fn a_memory_from_the_first_version_keeps_its_data() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("memory.db");
    let old = rusqlite::Connection::open(&db).unwrap();
    old.execute_batch(include_str!("../src/schema.sql")).unwrap();
    old.execute_batch(
        "INSERT INTO notes (kind, text, author, ts) VALUES ('decision', 'Keep it', 'claude', 1);
         PRAGMA user_version = 1;",
    )
    .unwrap();
    drop(old);
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| Store::open_at(&db, dir.path()).unwrap());
        }
    });
    let store = Store::open_at(&db, dir.path()).unwrap();
    assert_eq!(store.notes(None).unwrap()[0].text, "Keep it");
    assert!(describe(&store, "project", "A shop", "you"));
}

/// 40 chats and 300 MB of outputs, left by an app without the indexes.
#[test]
fn words_come_back_whole_and_at_once_from_a_large_old_memory() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("memory.db");
    let store = Store::open_at(&db, dir.path()).unwrap();
    store.conn.execute_batch("DROP INDEX events_words; DROP INDEX events_asked; DROP INDEX events_long; DROP INDEX events_steps; DROP INDEX notes_same").unwrap();
    let long = format!("  Prices are in cents.\n\n{}\tNever round. é😀\n", "all of it, ".repeat(20_000));
    store
        .atomic(|| {
            let mut add = store.conn.prepare(
                "INSERT INTO events (session, agent, ts, kind, title, body) VALUES (?1, 'claude', ?2, ?3, 't', ?4)",
            )?;
            for chat in 0..40_i64 {
                for turn in 0..50_i64 {
                    let (session, ts) = (format!("s{chat}"), chat * 1_000 + turn);
                    let text = if turn == 0 { long.clone() } else { format!("rule {turn}") };
                    add.execute((&session, ts, "prompt", text))?;
                    for _ in 0..3 {
                        add.execute((&session, ts, "tool", "x".repeat(50_000)))?;
                    }
                    add.execute((&session, ts, "reply", format!("done {turn}")))?;
                }
            }
            Ok(())
        })
        .unwrap();
    drop(store);
    let store = Store::open_at(&db, dir.path()).unwrap();
    let plan: String = store
        .conn
        .query_row(
            "EXPLAIN QUERY PLAN SELECT id FROM events WHERE kind != 'tool' AND kind = 'prompt' AND id < 9 ORDER BY id DESC",
            [],
            |row| row.get(3),
        )
        .unwrap();
    assert!(plan.contains("events_asked"), "{plan}");
    for asked in ["SELECT min(ts), max(ts) FROM events WHERE session = 's1'", "SELECT body FROM events WHERE session = 's1' AND kind = 'tool' AND tool = 'Todos' ORDER BY ts DESC, id DESC LIMIT 1"] {
        let plan: String = store.conn.query_row(&format!("EXPLAIN QUERY PLAN {asked}"), [], |row| row.get(3)).unwrap();
        assert!(plan.contains("events_steps") && !plan.contains("SCAN"), "{plan}");
    }
    let start = std::time::Instant::now();
    let talks = store.talks(3).unwrap();
    let words = store.words(&talks[0].session).unwrap();
    let took = start.elapsed();
    assert_eq!((talks.len(), talks[0].session.as_str(), talks[0].words), (3, "s39", 100));
    assert_eq!((words.len(), &words[0].text, words[0].by_person), (100, &long, true));
    assert_eq!((words[99].text.as_str(), words[99].by_person), ("done 49", false));
    println!("read in {took:?}");
    assert!(took.as_millis() < 100, "{took:?}");
}

#[test]
fn many_notes_are_saved_in_seconds() {
    let (_dir, store) = open();
    let start = std::time::Instant::now();
    store
        .atomic(|| {
            for at in 0..20_000 {
                let text = format!("Decision number {at} about prices, taxes and how the cart rounds them");
                let note = NewNote { kind: "decision".into(), text, author: "a".into(), ..NewNote::default() };
                store.put_note(None, &note, at)?;
            }
            Ok(())
        })
        .unwrap();
    println!("20,000 notes in {:?}", start.elapsed());
    assert_eq!(store.notes(None).unwrap().len(), 20_000);
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
}
