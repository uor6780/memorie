//! What a project says about itself, from files on disk to the memory, without any agent.

use std::{fs, path::Path, time::Duration};
use store::{AUTOMATIC, NewPurpose, Store};
use tempfile::TempDir;

fn write(dir: &TempDir, path: &str, text: &str) {
    let path = dir.path().join("shop").join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn project(files: &[(&str, &str)]) -> (TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    files.iter().for_each(|(path, text)| write(&dir, path, text));
    let store = Store::open_at(&dir.path().join("memory.db"), &dir.path().join("shop")).unwrap();
    sync(&store);
    (dir, store)
}

fn sync(store: &Store) {
    assert!(index::sync(store, Duration::from_secs(60)).unwrap().complete);
}

/// What `subject` is for, and who says it.
fn said(store: &Store, subject: &str) -> Option<(String, String)> {
    let mut all: Vec<_> = store.purposes().unwrap().into_iter().filter(|one| one.subject == subject).collect();
    assert!(all.len() < 2, "{all:?}");
    let one = all.pop()?;
    assert_eq!(one.automatic, one.author == AUTOMATIC);
    Some((one.purpose, one.author))
}

fn words(store: &Store, subject: &str) -> String {
    let (text, author) = said(store, subject).unwrap_or_default();
    assert!(text.is_empty() || author == AUTOMATIC, "{author}");
    text
}

#[test]
fn a_page_that_says_nothing_yet_gives_no_purpose() {
    let unsaid = format!("# Shop\n\n## About\n\n{}\n", store::registry::UNSAID);
    let wrapped = unsaid.replace("sentences on", "sentences\non");
    for page in [&unsaid, &wrapped] {
        let (dir, store) = project(&[("MEMORIE.md", page), ("a.js", "x\n")]);
        assert_eq!(said(&store, "project"), None);
        write(&dir, "README.md", "# Shop\n\nA shop that opens at night.\n");
        sync(&store);
        assert_eq!(words(&store, "project"), "A shop that opens at night.");
        write(&dir, "MEMORIE.md", &format!("{page}\nSells seats to whoever asks first.\n"));
        sync(&store);
        assert_eq!(words(&store, "project"), "Sells seats to whoever asks first.");
    }
}

const SHOP: [(&str, &str); 6] = [
    ("Cargo.toml", "[package]\nname = \"shop\"\ndescription = \"Sells tickets for small halls\"\n"),
    ("README.md", "# Shop\n\nA shop that opens at night.\n"),
    ("crates/seats/src/lib.rs", "//! Finds the free seats of a hall.\n\nuse x;\n"),
    ("crates/seats/src/plan.rs", "//! Draws where every chair stands.\n"),
    ("mail/README.md", "# Mail\n\nWrites to everybody who paid.\n"),
    ("mail/plain.js", "export const rate = 2\n"),
];

#[test]
fn files_folders_and_the_project_explain_themselves() {
    let (dir, store) = project(&SHOP);
    assert_eq!(words(&store, "project"), "Sells tickets for small halls");
    assert_eq!(words(&store, "folder:crates/seats"), "Finds the free seats of a hall.");
    assert_eq!(words(&store, "folder:mail"), "Writes to everybody who paid.");
    assert_eq!(words(&store, "file:crates/seats/src/plan.rs"), "Draws where every chair stands.");
    assert_eq!(said(&store, "file:mail/plain.js"), None);
    assert_eq!(said(&store, "folder:crates/seats/src"), None);

    write(&dir, "MEMORIE.md", "# Shop\n\n## About\n\nSells seats to whoever asks first.\n");
    write(&dir, "crates/seats/src/lib.rs", "//! Counts the chairs that nobody has taken.\n");
    sync(&store);
    assert_eq!(words(&store, "project"), "Sells seats to whoever asks first.");
    assert_eq!(words(&store, "folder:crates/seats"), "Counts the chairs that nobody has taken.");

    // One file at a time, as the watcher does.
    write(&dir, "mail/README.md", "# Mail\n\nPrints letters on real paper.\n");
    index::sync_file(&store, Path::new("mail/README.md")).unwrap();
    assert_eq!(words(&store, "folder:mail"), "Prints letters on real paper.");
    fs::remove_file(dir.path().join("shop/MEMORIE.md")).unwrap();
    index::sync_file(&store, Path::new("MEMORIE.md")).unwrap();
    assert_eq!(words(&store, "project"), "Sells tickets for small halls");
    fs::rename(dir.path().join("shop/mail"), dir.path().join("shop/post")).unwrap();
    sync(&store);
    assert_eq!(said(&store, "folder:mail"), None);
    assert_eq!(words(&store, "folder:post"), "Prints letters on real paper.");
    write(&dir, "post/README.md", "");
    sync(&store);
    assert_eq!(said(&store, "folder:post"), None);
    assert_eq!(said(&store, "file:post/README.md"), None);
}

#[test]
fn what_an_agent_or_a_person_wrote_stays() {
    let (dir, store) = project(&SHOP);
    let plan = "file:crates/seats/src/plan.rs";
    for (subject, purpose) in [("project", "Mine"), ("folder:mail", "Mine"), (plan, "Draws where every chair stands.")] {
        let new = NewPurpose { subject: subject.into(), purpose: purpose.into(), author: "claude".into(), ..NewPurpose::default() };
        assert!(store.set_purpose(&new).unwrap(), "the same words from an agent count as new: {subject}");
    }
    write(&dir, "mail/README.md", "# Mail\n\nPrints letters on real paper.\n");
    write(&dir, "README.md", "# Shop\n\nSomething else today.\n");
    write(&dir, "crates/seats/src/plan.rs", "//! Something else today.\n");
    sync(&store);
    for (subject, purpose) in [("project", "Mine"), ("folder:mail", "Mine"), (plan, "Draws where every chair stands.")] {
        assert_eq!(said(&store, subject), Some((purpose.into(), "claude".into())));
        assert_eq!(store.purpose(subject).unwrap().unwrap().author, "claude");
    }
    // What is shared is only what somebody wrote.
    assert_eq!(store.all_purposes().unwrap().len(), 3);
    assert!(store.purpose("folder:crates/seats").unwrap().is_none(), "nobody's word");
}

#[test]
fn a_memory_made_before_is_filled_once_and_keeps_everything() {
    let (_dir, store) = project(&SHOP);
    let new = NewPurpose { subject: "folder:mail".into(), purpose: "Mine".into(), author: "claude".into(), ..NewPurpose::default() };
    store.set_purpose(&new).unwrap();
    let before = store.purposes().unwrap();
    store.conn.execute_batch("DROP TABLE found_purposes; DELETE FROM sent WHERE session LIKE 'memorie-index-%'").unwrap();
    assert_eq!(store.purposes().unwrap().len(), 1, "it can be read before it is filled");
    // Without time it only starts, and the next one goes on.
    index::sync(&store, Duration::ZERO).unwrap();
    sync(&store);
    assert_eq!(store.purposes().unwrap(), before);
    let report = index::sync(&store, Duration::from_secs(60)).unwrap();
    assert!(!report.changed(), "{report:?}");
}
