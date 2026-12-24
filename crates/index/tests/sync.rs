use std::{fs, path::Path, time::Duration};
use store::{NewNote, Store};
use tempfile::TempDir;

const BUDGET: Duration = Duration::from_secs(60);

fn project(files: &[(&str, &str)]) -> (TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("project");
    fs::create_dir(&root).unwrap();
    let store = Store::open_at(&dir.path().join("db/memory.db"), &root).unwrap();
    for (path, text) in files {
        write(&store, path, text);
    }
    (dir, store)
}

fn write(store: &Store, path: &str, text: impl AsRef<[u8]>) {
    let path = store.root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn paths(store: &Store) -> Vec<String> {
    store.files().unwrap().into_iter().map(|file| file.path).collect()
}

fn matches(store: &Store, query: &str) -> Vec<(String, i64)> {
    store
        .conn
        .prepare(
            "SELECT c.path, c.line_start FROM chunks_fts JOIN chunks c ON c.id = chunks_fts.rowid
             WHERE chunks_fts MATCH ?1 ORDER BY c.path, c.line_start",
        )
        .unwrap()
        .query_map([query], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn links(store: &Store) -> Vec<(String, String)> {
    store.links().unwrap()
}

fn pair(src: &str, dst: &str) -> (String, String) {
    (src.to_owned(), dst.to_owned())
}

fn note(store: &Store, path: &str) -> i64 {
    store
        .add_note(&NewNote {
            kind: "finding".into(),
            text: format!("about {path}"),
            author: "test".into(),
            files: vec![path.into()],
            ..NewNote::default()
        })
        .unwrap()
}

fn status(store: &Store, id: i64) -> String {
    store.note(id).unwrap().unwrap().status
}

#[test]
fn indexes_only_wanted_files() {
    let (_dir, store) = project(&[
        ("src/main.rs", "fn main() {}\n"),
        (".github/workflows/ci.yml", "name: ci\n"),
        (".gitignore", "private/\n*.tmp\n"),
        ("private/a.md", "x"),
        ("a.tmp", "x"),
        ("node_modules/x/index.js", "x"),
        ("Cargo.lock", "x"),
        (".env", "KEY=1"),
        ("server.pem", "x"),
    ]);
    write(&store, "blob", b"ab\0cd");
    write(&store, "huge.txt", "a".repeat(1024 * 1024 + 1));
    let report = index::sync(&store, BUDGET).unwrap();
    assert!(report.complete);
    assert_eq!(paths(&store), [".github/workflows/ci.yml", "src/main.rs"]);
    for path in [".env", "private/a.md", "node_modules/x/index.js", "blob", "huge.txt", "../outside"] {
        index::sync_file(&store, Path::new(path)).unwrap();
    }
    assert_eq!(paths(&store).len(), 2);
}

#[test]
fn rescans_only_what_changed() {
    let (_dir, store) = project(&[("a.md", "# One\n"), ("b.md", "# Two\n")]);
    assert_eq!(index::sync(&store, BUDGET).unwrap().updated, 2);
    let again = index::sync(&store, BUDGET).unwrap();
    assert_eq!((again.scanned, again.updated, again.removed), (2, 0, 0));

    write(&store, "a.md", "# One changed\n");
    fs::remove_file(store.root.join("b.md")).unwrap();
    let report = index::sync(&store, BUDGET).unwrap();
    assert_eq!((report.updated, report.removed), (1, 1));
    assert_eq!(store.file("a.md").unwrap().unwrap().summary, "One changed");
    assert_eq!(matches(&store, "two"), []);
    assert_eq!(matches(&store, "changed"), [("a.md".to_owned(), 1)]);
}

#[test]
fn finds_words_inside_identifiers_with_true_lines() {
    let mut text = "x = 1\n".repeat(100);
    text.push_str("\nfunction render() {\n  return paymentDate\n}\n");
    let (_dir, store) = project(&[("src/invoiceTable.js", &text), ("b.py", "due_total = 1\n")]);
    index::sync(&store, BUDGET).unwrap();
    let found = matches(&store, "payment date");
    assert_eq!(found.len(), 1);
    assert!(found[0].1 > 40);
    assert_eq!(matches(&store, "due total"), [("b.py".to_owned(), 1)]);
    assert!(!matches(&store, "path_terms : table").is_empty());
}

#[test]
fn notes_go_stale_only_when_the_file_changes() {
    let (_dir, store) = project(&[("a.md", "one"), ("b.md", "one"), ("c.md", "one")]);
    let early = note(&store, "a.md");
    index::sync(&store, BUDGET).unwrap();
    let (changed, deleted) = (note(&store, "b.md"), note(&store, "c.md"));

    write(&store, "a.md", "one");
    index::sync(&store, BUDGET).unwrap();
    assert_eq!(status(&store, early), "current");

    write(&store, "a.md", "two!");
    write(&store, "b.md", "two!");
    fs::remove_file(store.root.join("c.md")).unwrap();
    index::sync(&store, BUDGET).unwrap();
    for id in [early, changed] {
        assert_eq!(status(&store, id), "stale");
    }
    assert!(store.note(deleted).unwrap().is_none());

    store.note_set_status(changed, "current").unwrap();
    write(&store, "b.md", "one");
    index::sync(&store, BUDGET).unwrap();
    assert_eq!(status(&store, changed), "current");
}

#[test]
fn a_decision_outlives_the_edit_that_applies_it() {
    let (_dir, store) = project(&[("a.md", "one")]);
    index::sync(&store, BUDGET).unwrap();
    let ids = ["decision", "failed_attempt", "todo"].map(|kind| {
        store
            .add_note(&NewNote {
                kind: kind.into(),
                text: format!("a {kind} about the file"),
                author: "test".into(),
                files: vec!["a.md".into()],
                ..NewNote::default()
            })
            .unwrap()
    });
    write(&store, "a.md", "two!");
    index::sync(&store, BUDGET).unwrap();
    for id in ids {
        assert_eq!(status(&store, id), "current");
    }
}

#[test]
fn links_follow_files_that_come_and_go() {
    let (_dir, store) = project(&[("a.ts", "import x from './b'\n"), ("c.md", "nothing\n")]);
    index::sync(&store, BUDGET).unwrap();
    assert_eq!(links(&store), []);
    write(&store, "b.ts", "export default 1\n");
    index::sync(&store, BUDGET).unwrap();
    assert_eq!(links(&store), [pair("a.ts", "b.ts")]);
    fs::remove_file(store.root.join("b.ts")).unwrap();
    index::sync_file(&store, Path::new("b.ts")).unwrap();
    assert_eq!(links(&store), []);
    write(&store, "b.ts", "export default 2\n");
    index::sync_file(&store, &store.root.join("b.ts")).unwrap();
    assert_eq!(links(&store), [pair("a.ts", "b.ts")]);
}

#[test]
fn edit_history_survives_a_scan() {
    let (_dir, store) = project(&[("a.md", "one")]);
    store.record_edit("s", "claude", "a.md", Some("wrote it")).unwrap();
    index::sync(&store, BUDGET).unwrap();
    let file = store.file("a.md").unwrap().unwrap();
    assert_eq!((file.edits, file.tokens), (1, 1));
    assert!(!file.hash.is_empty());
}

#[test]
fn stops_on_time_and_resumes() {
    let (_dir, store) = project(&[]);
    for n in 0..1500 {
        write(&store, &format!("d{}/f{n}.md", n % 30), format!("# File {n}\n{}", "some words here\n".repeat(200)));
    }
    assert!(!index::sync(&store, Duration::ZERO).unwrap().complete);
    let mut rounds = 0;
    loop {
        let before = paths(&store).len();
        let report = index::sync(&store, Duration::from_millis(400)).unwrap();
        rounds += 1;
        if report.complete {
            break;
        }
        assert!(paths(&store).len() > before, "no progress");
        assert!(rounds < 200);
    }
    assert_eq!(paths(&store).len(), 1500);
}

#[test]
fn a_busy_memory_is_not_an_error() {
    let (dir, store) = project(&[("a.md", "one")]);
    let other = Store::open_at(&dir.path().join("db/memory.db"), &store.root).unwrap();
    other.conn.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert!(!index::sync(&store, Duration::from_millis(50)).unwrap().complete);
    other.conn.execute_batch("ROLLBACK").unwrap();
    assert!(index::sync(&store, BUDGET).unwrap().complete);
    assert_eq!(paths(&store), ["a.md"]);
}

#[test]
fn scans_and_edits_at_once_end_on_the_last_version() {
    let (dir, store) = project(&[]);
    for n in 0..40 {
        write(&store, &format!("src/f{n}.md"), "# start\n");
    }
    index::sync(&store, BUDGET).unwrap();
    let db = dir.path().join("db/memory.db");
    std::thread::scope(|scope| {
        for agent in 0..4 {
            let (db, root) = (&db, &store.root);
            scope.spawn(move || {
                let store = Store::open_at(db, root).unwrap();
                for round in 0..40 {
                    let path = format!("src/f{}.md", (agent * 10 + round) % 40);
                    write(&store, &path, format!("# round{round} agent{agent}\n"));
                    index::sync_file(&store, Path::new(&path)).unwrap();
                    index::sync(&store, Duration::from_millis(20)).unwrap();
                }
            });
        }
    });
    assert!(index::sync(&store, BUDGET).unwrap().complete);
    let mut rows = store.conn.prepare("SELECT path, body FROM chunks WHERE kind = 'file'").unwrap();
    let rows: Vec<(String, String)> =
        rows.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap().map(Result::unwrap).collect();
    assert_eq!(rows.len(), 40);
    for (path, body) in rows {
        assert_eq!(fs::read_to_string(store.root.join(path)).unwrap().trim_end(), body);
    }
    let orphans: i64 = store
        .conn
        .query_row("SELECT count(*) FROM chunks_fts WHERE rowid NOT IN (SELECT id FROM chunks)", [], |row| row.get(0))
        .unwrap();
    assert_eq!(orphans, 0);
}

#[test]
fn odd_files_do_no_harm() {
    let (_dir, store) = project(&[
        ("empty.md", ""),
        ("spaces and ñ/día (1).md", "# accented\n"),
        ("quote'\"name.ts", "export const quoted = 1\n"),
        ("crlf.py", "def windows():\r\n    pass\r\n"),
        ("NEAR ( \"x.md", "# operators\n"),
    ]);
    write(&store, "latin1.txt", b"caf\xe9 latin\n");
    write(&store, "utf16.txt", b"\xff\xfeh\0i\0");
    write(&store, "one-line.json", format!("{{\"wide\":\"{}\"}}", "x ".repeat(400_000)));
    write(&store, "large.sql", "INSERT INTO t VALUES (1);\n".repeat(39_000));
    write(&store, "too-large.txt", "a line\n".repeat(200_000));
    let start = std::time::Instant::now();
    assert!(index::sync(&store, BUDGET).unwrap().complete);
    println!("odd files: {:?}", start.elapsed());
    let known = paths(&store);
    for path in ["empty.md", "spaces and ñ/día (1).md", "quote'\"name.ts", "crlf.py", "latin1.txt", "one-line.json", "large.sql"] {
        assert!(known.iter().any(|known| known == path), "{path} is missing from {known:?}");
    }
    assert!(!known.iter().any(|path| path == "utf16.txt" || path == "too-large.txt"));
    let (chunks, longest): (i64, i64) = store
        .conn
        .query_row("SELECT count(*), max(length(body)) FROM chunks", [], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap();
    println!("chunks {chunks}, longest {longest}");
    assert!(longest <= 8000);
    assert_eq!(index::sync(&store, BUDGET).unwrap().updated, 0);
}

/// Run with: cargo test --release -p index --test sync -- --ignored --nocapture
#[test]
#[ignore = "measures speed"]
fn speed_on_two_thousand_files() {
    let (_dir, store) = project(&[]);
    for n in 0..2000 {
        let body: String = (0..150)
            .map(|line| match line % 15 {
                0 => format!("export function loadPart{n}x{line}(orderTotal) {{\n"),
                14 => "}\n\n".to_owned(),
                _ => format!("  const itemValue{line} = orderTotal * {line} + readCache('{n}')\n"),
            })
            .collect();
        let text = format!("// Part {n} of the shop.\nimport x from './f{}'\n{body}", (n + 40) % 2000);
        write(&store, &format!("src/d{}/f{n}.ts", n % 40), text);
    }
    for label in ["first", "unchanged", "unchanged"] {
        let start = std::time::Instant::now();
        let report = index::sync(&store, BUDGET).unwrap();
        println!("{label}: {:?} {report:?}", start.elapsed());
    }
    let start = std::time::Instant::now();
    index::sync_file(&store, Path::new("src/d1/f1.ts")).unwrap();
    println!("one file: {:?}", start.elapsed());
    write(&store, "src/d1/f1.ts", "export const changed = 1\n");
    let start = std::time::Instant::now();
    let report = index::sync(&store, Duration::from_millis(50)).unwrap();
    println!("one change, 50 ms budget: {:?} {report:?}", start.elapsed());
}

#[test]
fn secrets_are_never_stored() {
    let secret = format!("ghp_{}", "a1B2c3D4e5F6".repeat(3));
    let (_dir, store) = project(&[("a.ts", &format!("const token = '{secret}'\nconst rate = 2\n"))]);
    index::sync(&store, BUDGET).unwrap();
    let body: String = store.conn.query_row("SELECT body FROM chunks", [], |row| row.get(0)).unwrap();
    assert!(!body.contains(&secret) && body.contains("rate"), "{body}");
    assert_eq!(matches(&store, &secret), []);
    assert!(!store.file("a.ts").unwrap().unwrap().summary.contains(&secret));
}

#[test]
fn many_new_files_at_once_get_the_links_of_files_that_were_there() {
    let imports: String = (0..200).map(|n| format!("import part{n}\n")).collect();
    let (_dir, store) = project(&[("main.py", &imports)]);
    index::sync(&store, BUDGET).unwrap();
    for n in 0..200 {
        write(&store, &format!("part{n}.py"), format!("x = {n}\n"));
    }
    // Too little time to read the rest of the project, but enough to know that it is pending.
    let mut report = index::sync(&store, Duration::from_millis(1900)).unwrap();
    assert!(report.complete && report.links_pending && links(&store).is_empty());
    report = index::sync(&store, BUDGET).unwrap();
    assert!(!report.links_pending);
    assert_eq!(links(&store).len(), 200);
    assert!(!index::sync(&store, Duration::from_millis(500)).unwrap().links_pending);
}
