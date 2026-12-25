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

/// Two versions of the same size, written within one tick of the clock, have the same size and time.
#[test]
fn a_second_version_in_the_same_instant_is_seen() {
    let (_dir, store) = project(&[]);
    let now = std::time::SystemTime::now();
    let write_now = |text: &str| {
        write(&store, "a.md", text);
        fs::File::options().write(true).open(store.root.join("a.md")).unwrap().set_modified(now).unwrap();
    };
    let body = || -> String {
        store.conn.query_row("SELECT body FROM chunks WHERE path = 'a.md'", [], |row| row.get(0)).unwrap()
    };
    write_now("# first");
    index::sync(&store, BUDGET).unwrap();
    write_now("# other");
    index::sync(&store, BUDGET).unwrap();
    assert_eq!(body(), "# other");
    write_now("# third");
    index::sync_file(&store, Path::new("a.md")).unwrap();
    write_now("# again");
    index::sync(&store, BUDGET).unwrap();
    assert_eq!(body(), "# again");
}

/// Once the instant has passed the file is trusted, so it is not read on every scan for ever.
#[test]
fn a_file_that_rests_is_trusted_again() {
    let (_dir, store) = project(&[("a.md", "# first")]);
    let time = fs::metadata(store.root.join("a.md")).unwrap().modified().unwrap();
    let real = time.duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let stored = || store.file("a.md").unwrap().unwrap().mtime;
    index::sync(&store, BUDGET).unwrap();
    assert_ne!(stored(), real);
    std::thread::sleep(Duration::from_millis(2100));
    index::sync(&store, BUDGET).unwrap();
    assert_eq!(stored(), real);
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

fn quoting(store: &Store, kind: &str, text: &str, files: &[&str]) -> i64 {
    store
        .add_note(&NewNote {
            kind: kind.into(),
            text: text.into(),
            author: "test".into(),
            files: files.iter().map(|file| (*file).to_owned()).collect(),
            ..NewNote::default()
        })
        .unwrap()
}

#[test]
fn a_note_may_be_old_when_what_it_names_leaves_the_project() {
    let (_dir, store) = project(&[
        ("a.rs", "fn pay_twice() {}\nfn keep_me() {}\n"),
        ("b.rs", "fn other() { pay_twice() }\n"),
        ("c.rs", "fn c() {}\n"),
    ]);
    index::sync(&store, BUDGET).unwrap();
    let named = "`pay_twice` charges two times";
    let [finding, todo] = ["finding", "todo"].map(|kind| quoting(&store, kind, named, &["c.rs"]));
    let [decision, attempt] = ["decision", "failed_attempt"].map(|kind| quoting(&store, kind, named, &["c.rs"]));
    let kept = quoting(&store, "todo", "Test keep_me and `never_there`", &["a.rs"]);
    let of = |id| status(&store, id);

    write(&store, "b.rs", "fn other() {}\n");
    index::sync(&store, BUDGET).unwrap();
    assert_eq!((of(finding), of(todo)), ("current".into(), "current".into()), "it is still in a.rs");

    // An edit seen alone may be half of a move, so only a full look decides.
    write(&store, "a.rs", "fn keep_me() {}\n");
    index::sync_file(&store, Path::new("a.rs")).unwrap();
    assert_eq!(of(finding), "current");
    index::sync(&store, BUDGET).unwrap();
    assert_eq!((of(finding), of(todo)), ("stale".into(), "stale".into()));
    assert_eq!((of(decision), of(attempt), of(kept)), ("current".into(), "current".into(), "current".into()));

    // Written with the name already gone, so it is not about to be proved old.
    let after = quoting(&store, "finding", "`pay_twice` is gone", &["c.rs"]);
    write(&store, "c.rs", "fn c() { pay_twice() }\n");
    index::sync(&store, BUDGET).unwrap();
    assert_eq!((of(finding), of(after)), ("stale".into(), "stale".into()), "the file they cite is another now");
    assert_eq!(of(todo), "current", "the name is back");

    fs::remove_file(store.root.join("c.rs")).unwrap();
    index::sync(&store, BUDGET).unwrap();
    write(&store, "c.rs", "fn c() {}\n");
    index::sync(&store, BUDGET).unwrap();
    assert_eq!(of(todo), "stale");
}

#[test]
fn a_name_that_moves_to_another_file_keeps_its_note() {
    let (_dir, store) = project(&[("a.rs", "fn pay_twice() {}\nfn a() {}\n")]);
    index::sync(&store, BUDGET).unwrap();
    let id = quoting(&store, "todo", "Split pay_twice", &[]);
    write(&store, "a.rs", "fn a() {}\n");
    index::sync_file(&store, Path::new("a.rs")).unwrap();
    write(&store, "b.rs", "fn pay_twice() {}\n");
    index::sync(&store, BUDGET).unwrap();
    assert_eq!(status(&store, id), "current");
    // What the person decides about the note stays.
    fs::remove_file(store.root.join("b.rs")).unwrap();
    index::sync(&store, BUDGET).unwrap();
    assert_eq!(status(&store, id), "stale");
    store.note_set_status(id, "current").unwrap();
    write(&store, "a.rs", "fn a2() {}\n");
    index::sync(&store, BUDGET).unwrap();
    assert_eq!(status(&store, id), "current");
}

#[test]
fn new_rules_reach_files_that_did_not_change() {
    let (_dir, store) = project(&[("a.md", "[b](b.md)"), ("b.md", "x"), ("c.md", "y")]);
    index::sync(&store, BUDGET).unwrap();
    // As an earlier version left it.
    store.clear_sent("memorie-index-rules").unwrap();
    store.set_links("a.md", &["c.md".to_owned()]).unwrap();
    assert!(index::sync(&store, Duration::from_millis(500)).unwrap().links_pending);
    assert_eq!(links(&store), [pair("a.md", "c.md")]);
    assert!(index::sync(&store, BUDGET).unwrap().changed(), "what shows the links has to draw them again");
    assert_eq!(links(&store), [pair("a.md", "b.md")]);
    assert!(!index::sync(&store, BUDGET).unwrap().changed());
}

#[test]
fn a_crate_root_written_after_its_modules_gets_their_links() {
    let (_dir, store) = project(&[("src/pay.rs", "use crate::Total;\n"), ("src/pay/card.rs", "use super::Pay;\n"), ("a.md", "x")]);
    index::sync(&store, BUDGET).unwrap();
    assert_eq!(links(&store), [pair("src/pay/card.rs", "src/pay.rs")]);
    write(&store, "src/lib.rs", "pub struct Total;\n");
    index::sync(&store, BUDGET).unwrap();
    assert_eq!(links(&store), [pair("src/pay.rs", "src/lib.rs"), pair("src/pay/card.rs", "src/pay.rs")]);
}

#[test]
fn a_mark_at_the_start_does_not_hide_the_title() {
    let (_dir, store) = project(&[("a.md", "\u{feff}# Billing\nwords\n")]);
    index::sync(&store, BUDGET).unwrap();
    assert_eq!(store.file("a.md").unwrap().unwrap().summary, "Billing");
}

fn git(folder: &Path, args: &[&str]) {
    let run = std::process::Command::new("git").current_dir(folder).args(args).output().unwrap();
    assert!(run.status.success(), "{args:?}: {}", String::from_utf8_lossy(&run.stderr));
}

#[test]
fn a_build_folder_counts_when_git_tracks_it() {
    let (_dir, store) = project(&[
        ("docs/build/plan.md", "# Plan\n"),
        ("docs/build/deep/a.md", "# Deep\n"),
        ("build/out.js", "x"),
        ("node_modules/x/i.js", "x"),
        ("vendor/v/v.go", "x"),
        ("a.md", "x"),
    ]);
    index::sync(&store, BUDGET).unwrap();
    assert_eq!(paths(&store), ["a.md"], "without Git, only the names tell");
    git(&store.root, &["init", "-q"]);
    git(&store.root, &["add", "a.md", "docs", "node_modules", "vendor"]);
    // Left there by a build, next to the documents.
    write(&store, "docs/build/page.html", "x");
    index::sync(&store, BUDGET).unwrap();
    assert_eq!(paths(&store), ["a.md", "docs/build/deep/a.md", "docs/build/plan.md"]);
    assert!(index::sizes(&store.root).contains_key("docs/build/deep"));
    for (path, matters) in [("docs/build/plan.md", true), ("docs/build/page.html", false), ("build/out.js", false), ("vendor/v/v.go", false)] {
        assert_eq!(index::may_matter(&store.root, &store.root.join(path)), matters, "{path}");
        index::sync_file(&store, Path::new(path)).unwrap();
    }
    write(&store, "docs/build/plan.md", "# New plan\n");
    index::sync_file(&store, Path::new("docs/build/plan.md")).unwrap();
    assert_eq!(store.file("docs/build/plan.md").unwrap().unwrap().summary, "New plan");
    assert_eq!(paths(&store).len(), 3);
}

#[test]
fn a_tracked_build_folder_counts_in_a_part_of_a_repository() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("whole/part");
    fs::create_dir_all(root.join("docs/build")).unwrap();
    fs::write(root.join("docs/build/plan.md"), "# Plan\n").unwrap();
    git(&dir.path().join("whole"), &["init", "-q"]);
    git(&dir.path().join("whole"), &["add", "."]);
    let store = Store::open_at(&dir.path().join("db/memory.db"), &root).unwrap();
    index::sync(&store, BUDGET).unwrap();
    assert_eq!(paths(&store), ["docs/build/plan.md"]);
}

#[test]
fn a_finding_is_current_again_when_its_file_is_as_it_was() {
    let (_dir, store) = project(&[("a.md", "one"), ("b.md", "one"), ("c.md", "keep")]);
    index::sync(&store, BUDGET).unwrap();
    let both = quoting(&store, "finding", "about both", &["a.md", "b.md"]);
    let judged = quoting(&store, "finding", "judged by a person", &["a.md"]);
    let set = |path: &str, text: &str| {
        write(&store, path, text);
        index::sync(&store, BUDGET).unwrap();
    };
    set("a.md", "two!");
    set("b.md", "two!");
    assert_eq!(status(&store, both), "stale");
    set("a.md", "one");
    assert_eq!(status(&store, both), "stale", "the other file is still different");
    set("b.md", "one");
    assert_eq!(status(&store, both), "current");

    // Gone, back with other content, and then as it was.
    fs::remove_file(store.root.join("a.md")).unwrap();
    index::sync(&store, BUDGET).unwrap();
    set("a.md", "three");
    assert_eq!(status(&store, both), "stale");
    set("a.md", "one");
    assert_eq!(status(&store, both), "current");

    // Only a mark made here is taken back.
    store.note_set_status(judged, "stale").unwrap();
    set("a.md", "four!");
    set("a.md", "one");
    assert_eq!((status(&store, judged), status(&store, both)), ("stale".into(), "current".into()));
}

#[test]
fn a_finding_comes_back_when_both_its_file_and_its_name_do() {
    let (_dir, store) = project(&[("a.rs", "fn pay_twice() {}\n"), ("b.rs", "fn b() {}\n")]);
    index::sync(&store, BUDGET).unwrap();
    let id = quoting(&store, "finding", "`pay_twice` is slow", &["b.rs"]);
    let set = |path: &str, text: &str, expected: &str| {
        write(&store, path, text);
        index::sync(&store, BUDGET).unwrap();
        assert_eq!(status(&store, id), expected, "{path} {text}");
    };
    set("a.rs", "fn a() {}\n", "stale");
    set("b.rs", "fn b2() {}\n", "stale");
    set("a.rs", "fn pay_twice() {}\n", "stale");
    set("b.rs", "fn b() {}\n", "current");
    set("b.rs", "fn b2() {}\n", "stale");
    set("a.rs", "fn a() {}\n", "stale");
    set("b.rs", "fn b() {}\n", "stale");
    set("a.rs", "fn pay_twice() {}\n", "current");
}

/// Names like these could write lines of their own in what an agent reads.
#[cfg(unix)]
#[test]
fn names_of_more_than_one_line_stay_out_and_old_ones_leave() {
    let (_dir, store) = project(&[("src/a.rs", "fn alpha() {}\n")]);
    for mark in ['\n', '\r', '\u{b}', '\u{85}', '\u{2028}', '\u{2029}'] {
        write(&store, &format!("src/x{mark}FORGED.rs"), "fn forged() {}\n");
        write(&store, &format!("x{mark}FORGED/deep.rs"), "fn forged() {}\n");
        assert_eq!(store.rel_path(Path::new(&format!("src/x{mark}FORGED.rs"))), None);
        index::sync_file(&store, &store.root.join(format!("src/x{mark}FORGED.rs"))).unwrap();
    }
    // An older version put this one in, with a note.
    let old = "src/x\nFORGED.rs";
    store.conn.execute("INSERT INTO files (path, hash, size, mtime) VALUES (?1, 'old', 1, 1)", [old]).unwrap();
    store.conn.execute("INSERT INTO chunks (kind, ref, path, title, body) VALUES ('file', ?1, ?1, ?1, 'fn forged() {}')", [old]).unwrap();
    let id = store.add_note(&NewNote { kind: "decision".into(), text: "Both stay".into(), files: vec![old.into(), "src/a.rs".into()], ..NewNote::default() }).unwrap();

    index::sync(&store, BUDGET).unwrap();
    assert_eq!(paths(&store), ["src/a.rs"]);
    assert!(matches(&store, "forged").is_empty());
    let left: i64 = store.conn.query_row("SELECT count(*) FROM chunks WHERE path LIKE '%FORGED%'", [], |row| row.get(0)).unwrap();
    assert_eq!(left, 0);
    let kept: Vec<String> = store.note(id).unwrap().unwrap().files.into_iter().map(|file| file.path).collect();
    assert_eq!(kept, ["src/a.rs"]);
    assert!(store.notices_pending().unwrap().iter().all(|notice| !notice.paths().iter().any(|path| path.contains("FORGED"))));
    assert!(!index::sync(&store, BUDGET).unwrap().changed());
}
