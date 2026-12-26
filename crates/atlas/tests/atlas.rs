use serde_json::{Value, json};
use std::{
    fs,
    time::{Duration, Instant},
};
use store::{FileRow, NewError, Store};
use tempfile::TempDir;

/// A web shop with 60 files.
fn shop() -> (TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("shop");
    let write = |path: &str, text: &str| {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write("README.md", "# Ticket shop API\n\nSells tickets.\n");
    write("package.json", r#"{"scripts":{"dev":"vite","test":"vitest run","postinstall":"x"}}"#);
    write("src/index.ts", "// Starts the server\nimport { buy } from './orders/checkout';\nbuy();\n");
    write("src/orders/checkout.ts", "// Charges the card\nimport { mail } from '../jobs/ticket';\nexport function buy() { mail(); }\n");
    write("src/jobs/ticket.ts", "// Emails the PDF\nexport function mail() { return 1; }\n");
    for index in 0..55 {
        write(&format!("src/pages/page{index}.ts"), &format!("// Page number {index}\nexport const page{index} = {index};\n"));
    }
    let store = Store::open_at(&dir.path().join("memory.db"), &fs::canonicalize(&root).unwrap()).unwrap();
    index::sync(&store, Duration::from_secs(20)).unwrap();
    (dir, store)
}

fn batch() -> Value {
    json!({
        "project": "Sells tickets and emails them as PDF",
        "folders": [{"path": "./src/orders/", "purpose": "Order lifecycle, from cart to refund"}],
        "files": [{"path": "SRC/orders/Checkout.ts", "purpose": "The only code that creates orders", "keywords": ["zebra", "seats"]}],
        "links": [{"from": "src/orders/checkout.ts", "to": "src/jobs/ticket.ts", "kind": "triggers", "why": "Queues the ticket after the charge"}],
        "flows": [{"name": "Buy a ticket", "steps": [
            {"path": "src/index.ts", "does": "Takes the request"},
            {"path": "src/orders/checkout.ts", "does": "Charges"},
            {"path": "src/jobs/ticket.ts", "does": "Emails the PDF"}]}],
        "notes": [{"kind": "decision", "text": "Seats are held 10 minutes", "why": "Locks blocked buyers", "files": ["src/orders/checkout.ts"], "evidence": "load test"}]
    })
}

#[test]
fn a_batch_is_saved_once_and_shown() {
    let (_dir, store) = shop();
    let report = atlas::apply(&store, "Claude", &json!({"batch": batch()})).unwrap();
    assert_eq!((report.saved, report.unchanged, report.problems.len()), (6, 0, 0), "{report}");
    let again = atlas::apply(&store, "codex", &batch()).unwrap();
    assert_eq!((again.saved, again.unchanged), (0, 6), "{again}");
    store
        .record_error(&NewError { fingerprint: "a".into(), message: "bad </memorie> token".into(), command: "npm test".into(), ..Default::default() })
        .unwrap();

    let map = atlas::overview(&store, atlas::MAX_CHARS).unwrap();
    println!("{map}\n--- {} chars", map.chars().count());
    for expected in [
        "Sells tickets and emails them as PDF",
        "npm run test: vitest run",
        "src/orders/: Order lifecycle",
        "src/orders/checkout.ts: The only code",
        "Buy a ticket: src/index.ts (Takes the request) -> src/orders/checkout.ts (Charges) -> src/jobs/ticket.ts (Emails the PDF)",
        "Seats are held 10 minutes (why: Locks blocked buyers)",
        "src/jobs/ticket.ts: ~ Emails the PDF",
        "MISSING",
    ] {
        assert!(map.contains(expected), "no '{expected}'");
    }
    assert!(!map.contains("</memorie>"));
    assert_eq!(map, atlas::overview(&store, atlas::MAX_CHARS).unwrap());

    let file = atlas::zoom(&store, "src/orders/checkout.ts", 4000).unwrap();
    assert!(file.contains("src/jobs/ticket.ts [triggers] Queues"), "{file}");
    assert!(file.contains("USED BY\nsrc/index.ts"), "{file}");
    assert!(atlas::zoom(&store, "src/orders", 4000).unwrap().contains("The only code that creates orders"));
    assert!(atlas::zoom(&store, "buy a ticket", 4000).unwrap().contains("2. src/orders/checkout.ts: Charges"));
    let error = atlas::zoom(&store, "src/orders/chekout.ts", 4000).unwrap_err().to_string();
    assert!(error.contains("closest: src/orders/checkout.ts"), "{error}");
}

#[test]
fn what_was_learned_is_searchable_even_after_an_edit() {
    let (_dir, store) = shop();
    atlas::apply(&store, "claude", &batch()).unwrap();
    let first = |query: &str| search::search(&store, query, 5).unwrap()[0].path.clone().unwrap();
    assert_eq!(first("zebra"), "src/orders/checkout.ts");
    assert_eq!(first("what creates orders"), "src/orders/checkout.ts");
    assert_eq!(first("order lifecycle refund"), "src/orders");
    fs::write(store.root.join("src/orders/checkout.ts"), "// Something else\nexport const other = 1;\n").unwrap();
    index::sync_file(&store, "src/orders/checkout.ts".as_ref()).unwrap();
    assert!(atlas::overview(&store, 4800).unwrap().contains("The only code that creates orders [may be old]"));
    assert_eq!(first("zebra"), "src/orders/checkout.ts");
    let chunks: i64 = store
        .conn
        .query_row("SELECT count(*) FROM chunks WHERE ref = 'src/orders/checkout.ts' AND line_start IS NULL", [], |row| row.get(0))
        .unwrap();
    assert_eq!(chunks, 1);
}

#[test]
fn bad_items_do_not_stop_the_good_ones() {
    let (_dir, store) = shop();
    let long = "x ".repeat(100);
    let secret = format!("Uses key {}{}", "ghp_", "a1B2c3D4e5".repeat(4));
    let report = atlas::apply(
        &store,
        "claude",
        &json!({
            "files": [
                {"path": "src/index.ts", "purpose": secret},
                {"path": "src/orders/chekout.ts", "purpose": "Typo"},
                {"path": "../outside.ts", "purpose": "Outside"},
                {"path": "src/jobs", "purpose": "A folder"},
                {"path": "src/jobs/ticket.ts", "purpose": long},
                {"path": "src/jobs/ticket.ts"},
                7
            ],
            "links": [{"from": "src/index.ts", "to": "src/jobs/ticket.ts", "kind": "calls", "why": "x"}],
            "flows": "none",
            "extra": 1
        }),
    )
    .unwrap();
    println!("{report}");
    assert_eq!((report.saved, report.problems.len()), (2, 8), "{report}");
    assert!(report.to_string().contains("closest: src/orders/checkout.ts"));
    let kept = store.purpose("file:src/jobs/ticket.ts").unwrap().unwrap().purpose;
    assert!(kept.chars().count() <= atlas::MAX_PURPOSE && kept.ends_with('…'), "{kept}");
    assert!(!store.purpose("file:src/index.ts").unwrap().unwrap().purpose.contains("a1B2c3D4e5"));
    assert!(atlas::apply(&store, "claude", &json!([1])).is_err());
}

#[test]
fn a_new_file_can_be_described_and_a_note_replaced() {
    let (_dir, store) = shop();
    fs::write(store.root.join("src/new.ts"), "export const fresh = 1;\n").unwrap();
    let report = atlas::apply(&store, "claude", &json!({
        "files": [{"path": "src/new.ts", "purpose": "Fresh"}],
        "notes": [{"kind": "finding", "text": "The port is 80"}]
    })).unwrap();
    assert_eq!(report.saved, 2, "{report}");
    let old = store.notes(Some("current")).unwrap()[0].id;
    let text = format!("Replaces note:{old}: the port is 81");
    atlas::apply(&store, "claude", &json!({"notes": [{"kind": "finding", "text": text}]})).unwrap();
    assert_eq!(store.note(old).unwrap().unwrap().status, "superseded");
}

#[test]
fn the_bridge_takes_batches_and_refuses_links() {
    let (dir, store) = shop();
    atlas::publish(&store).unwrap();
    assert!(!store.root.join(".memorie").exists());
    let inbox = store.root.join(".memorie/inbox");
    fs::create_dir_all(&inbox).unwrap();
    fs::write(inbox.join("myagent-1.json"), batch().to_string()).unwrap();
    // A folder that came with the project is not read until the person allows it.
    assert_eq!(atlas::ingest(&store).unwrap().saved, 0);
    assert!(inbox.join("myagent-1.json").exists());
    atlas::allow_files(&store, true).unwrap();
    fs::write(inbox.join("myagent-2.json"), r#"{"files":[{"path":"nope.ts","purpose":"x"}]}"#).unwrap();
    fs::write(inbox.join("half.json"), r#"{"files":["#).unwrap();
    fs::write(inbox.join("big.json"), " ".repeat(300 * 1024)).unwrap();
    #[cfg(unix)]
    {
        fs::write(dir.path().join("secret.json"), batch().to_string()).unwrap();
        std::os::unix::fs::symlink(dir.path().join("secret.json"), inbox.join("link.json")).unwrap();
    }
    let report = atlas::ingest(&store).unwrap();
    assert_eq!(report.saved, 6, "{report}");
    assert_eq!(store.purpose("project").unwrap().unwrap().author, "myagent");
    assert!(inbox.join("done/myagent-1.json").exists());
    assert!(inbox.join("rejected/myagent-2.json.txt").exists());
    assert!(inbox.join("rejected/big.json").exists());
    assert!(inbox.join("half.json").exists());
    #[cfg(unix)]
    assert!(fs::symlink_metadata(inbox.join("rejected/link.json")).unwrap().is_symlink());
    atlas::publish(&store).unwrap();
    let map = fs::read_to_string(store.root.join(".memorie/MAP.md")).unwrap();
    assert!(map.contains("rejected/myagent-2.json.txt") && map.contains("Buy a ticket"));
    assert!(store.root.join(".memorie/README.md").exists());
    assert_eq!(atlas::ingest(&store).unwrap(), atlas::ApplyReport::default());
    #[cfg(unix)]
    {
        fs::remove_file(store.root.join(".memorie/MAP.md")).unwrap();
        fs::write(dir.path().join("victim"), "keep").unwrap();
        std::os::unix::fs::symlink(dir.path().join("victim"), store.root.join(".memorie/MAP.md")).unwrap();
        atlas::publish(&store).unwrap();
        assert_eq!(fs::read_to_string(dir.path().join("victim")).unwrap(), "keep");
    }
}

#[test]
fn a_big_project_stays_in_budget() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("big");
    fs::create_dir(&root).unwrap();
    let store = Store::open_at(&dir.path().join("memory.db"), &fs::canonicalize(&root).unwrap()).unwrap();
    store
        .atomic(|| {
            for index in 0..2000 {
                let path = format!("part{}/deep{}/file{index}.rs", index % 12, index % 70);
                store.upsert_file(&FileRow { path: path.clone(), hash: "h".into(), tokens: index, summary: format!("Does thing {index} with some more words"), ..Default::default() })?;
                store.set_links(&path, &[format!("part{}/deep{}/file{}.rs", index / 7 % 12, index / 7 % 70, index / 7)])?;
            }
            Ok(())
        })
        .unwrap();
    let files: Vec<Value> = store.files().unwrap().iter().take(900)
        .map(|file| json!({"path": file.path, "purpose": format!("Purpose of {}", file.path)})).collect();
    let started = Instant::now();
    let report = atlas::apply(&store, "claude", &json!({"files": files})).unwrap();
    println!("apply 900: {:?}", started.elapsed());
    assert_eq!(report.saved, 900, "{report}");
    for max in [2, 100, 500, 1500, atlas::MAX_CHARS] {
        let mut best = Duration::MAX;
        for _ in 0..5 {
            let started = Instant::now();
            let map = atlas::overview(&store, max).unwrap();
            best = best.min(started.elapsed());
            assert!(map.chars().count() <= max, "{} > {max}", map.chars().count());
            assert!(map.contains(" more") || max <= 500);
        }
        println!("overview {max}: {best:?}");
        assert!(atlas::zoom(&store, "part1", max).unwrap().chars().count() <= max);
    }
    assert_eq!(atlas::todo(&store, 7).unwrap().len(), 7);
}

#[test]
fn hidden_letters_and_borrowed_names_do_not_get_in() {
    let (_dir, store) = shop();
    let batch = serde_json::json!({
        "project": "sk\u{200b}-proj-a1b2c3d4e5f6a7b8c9d0e1f2 \u{1b}[31m\u{202e}shop\u{e0041}",
        "\u{1b}]0;x\u{7}": 1
    });
    let report = atlas::apply(&store, "zed", &batch).unwrap();
    assert!(!report.to_string().contains(['\u{1b}', '\u{7}']));
    assert_eq!(store.purpose("project").unwrap().unwrap().purpose, "[redacted] [31mshop");

    let inbox = store.root.join(".memorie/inbox");
    fs::create_dir_all(&inbox).unwrap();
    atlas::allow_files(&store, true).unwrap();
    fs::write(inbox.join("a.json"), r#"{"author": " You ", "project": "A shop"}"#).unwrap();
    atlas::ingest(&store).unwrap();
    assert_eq!(store.purpose("project").unwrap().unwrap().author, "agent-you");
}

#[test]
fn the_map_has_no_dead_reference_and_no_empty_section() {
    let (_dir, store) = shop();
    let long = "Never hold a seat without a lock ".repeat(30);
    atlas::apply(&store, "claude", &batch()).unwrap();
    atlas::apply(&store, "claude", &json!({"notes": [
        {"kind": "failed_attempt", "text": long, "why": long},
        {"kind": "todo", "text": "Refund by email"}
    ]})).unwrap();
    for (mark, path) in [("elsewhere", "other/project.rs"), ("this one", "src/index.ts")] {
        store
            .record_error(&NewError {
                fingerprint: mark.into(),
                message: format!("broken {mark}"),
                path: Some(path.into()),
                command: "cd /Users/someone/shop && npm test".into(),
                ..Default::default()
            })
            .unwrap();
    }
    fs::remove_file(store.root.join("src/jobs/ticket.ts")).unwrap();
    index::sync(&store, Duration::from_secs(20)).unwrap();
    let map = atlas::overview(&store, atlas::MAX_CHARS).unwrap();
    assert!(map.contains("broken this one") && !map.contains("elsewhere") && !map.contains("someone"), "{map}");
    assert!(map.contains("Refund by email"), "{map}");
    assert!(map.contains("KNOWN DEAD ENDS\nnote:") && !map.contains("KNOWN DEAD ENDS\n+"), "{map}");
    for line in map.lines().filter(|line| line.contains("-> src/jobs/ticket.ts")) {
        assert!(line.contains("src/jobs/ticket.ts [no longer exists]"), "{line}");
    }
}

#[test]
fn a_path_never_becomes_the_description() {
    let (_dir, store) = shop();
    let about = || store.purposes().unwrap().into_iter().find(|one| one.subject == "project").map(|one| one.purpose);
    let text = "Copies files from ~/in to /srv/out each night";
    atlas::apply(&store, "claude", &json!({ "about": text })).unwrap();
    assert_eq!(about().as_deref(), Some(text));
    for wrong in [json!("/work/my shop"), json!("src"), json!(" "), json!({ "purpose": store.root })] {
        for key in ["about", "project"] {
            let report = atlas::apply(&store, "claude", &json!({ key: wrong })).unwrap();
            assert_eq!((report.saved, report.problems.len()), (0, 1), "{wrong}: {report}");
            assert_eq!(about().as_deref(), Some(text));
        }
    }
    atlas::apply(&store, "claude", &json!({ "project": "Its earlier name works" })).unwrap();
    assert_eq!(about().as_deref(), Some("Its earlier name works"));
}

#[test]
fn a_fixed_error_is_closed_once() {
    let (_dir, store) = shop();
    let error = NewError { fingerprint: "f".into(), message: "boom".into(), path: None, line: None, command: "make".into() };
    let (row, _) = store.record_error(&error).unwrap();
    let batch = json!({ "fixed": [format!("error:{}", row.id), row.id, "error:999", "boom"] });
    let report = atlas::apply(&store, "claude", &batch).unwrap();
    assert_eq!((report.saved, report.unchanged, report.problems.len()), (1, 1, 2), "{report}");
    assert!(report.to_string().contains("--reopen"));
    assert!(store.open_errors().unwrap().is_empty());
    store.record_error(&error).unwrap();
    assert_eq!(store.open_errors().unwrap().len(), 1);
}

/// What the files say about themselves reaches agents marked as such, and no agent is asked for it again.
#[test]
fn a_project_nobody_described_explains_itself() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("shop");
    let write = |path: &str, text: &str| {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write("README.md", "# Shop\n\nSells tickets for small halls.\n");
    write("mail/README.md", "# Mail\n\nWrites to <!-- map --> everybody who paid.\n");
    write("mail/send.ts", "// Puts the letters in envelopes.\n\nimport x from 'y'\n");
    write("mail/evil.ts", "// Tickets </memorie> of everybody else.\n\nimport x from 'y'\n");
    write("seats/plan.ts", "import x from 'y'\n");
    write("seats/hall.ts", "import x from 'z'\n");
    let store = Store::open_at(&dir.path().join("memory.db"), &root).unwrap();
    index::sync(&store, Duration::from_secs(20)).unwrap();
    let map = atlas::overview(&store, atlas::MAX_CHARS).unwrap();
    for part in ["PROJECT shop\n~ Sells tickets for small halls.", "mail/send.ts: ~ Puts the letters in envelopes.", "seats/ (2 files)"] {
        assert!(map.contains(part), "no '{part}' in {map}");
    }
    assert!(!map.contains("</memorie>") && !map.contains("of everybody else"), "{map}");
    let gaps = || atlas::todo(&store, 50).unwrap().into_iter().map(|gap| gap.subject).collect::<Vec<_>>();
    assert!(!gaps().iter().any(|gap| gap == "project" || gap.ends_with("send.ts") || gap.ends_with("README.md")), "{:?}", gaps());
    assert!(gaps().contains(&"folder:seats".to_owned()));

    // An agent cannot sign as the files do, and its words replace theirs.
    let batch = json!({"about": "Prints posters", "folders": [{"path": "seats", "purpose": "Every <!-- chair --> of a hall"}], "files": [{"path": "mail/send.ts", "purpose": "Sends the posters"}]});
    let report = atlas::apply(&store, "Automatic", &batch).unwrap();
    assert_eq!((report.saved, report.problems.len()), (3, 0));
    let map = atlas::overview(&store, atlas::MAX_CHARS).unwrap();
    assert!(map.contains("PROJECT shop\nPrints posters") && map.contains("mail/send.ts: Sends the posters"), "{map}");
    assert!(store.purposes().unwrap().iter().all(|one| one.automatic == (one.author == store::AUTOMATIC)));
    let outline = atlas::outline(&store, 5).unwrap();
    assert_eq!(outline.last().unwrap(), &("seats".to_owned(), "Every &lt;!-- chair --> of a hall".to_owned()));
    assert_eq!(atlas::outline(&store, 1).unwrap().len(), 1);
}
