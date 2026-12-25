//! Only the first test depends on where the data is, which is set for the whole process.
#![cfg(unix)]

use std::{env, fs, os::unix::fs::PermissionsExt, thread};
use store::{NewNote, Store, registry};

fn note(text: &str) -> NewNote {
    NewNote { kind: "decision".into(), text: text.into(), author: "claude".into(), ..NewNote::default() }
}

#[test]
fn a_memory_survives_a_moved_folder_a_damaged_file_and_a_newer_version() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    unsafe { env::set_var("MEMORIE_HOME", &data) };
    let texts = |store: &Store| store.notes(None).unwrap().into_iter().map(|note| note.text).collect::<Vec<_>>();
    let base = fs::canonicalize(dir.path()).unwrap();
    let (shop, moved) = (base.join("shop"), base.join("work/store"));
    fs::create_dir_all(shop.join(".git")).unwrap();
    fs::create_dir(base.join("work")).unwrap();
    let store = Store::open(&shop).unwrap();
    store.add_note(&note("Keep it")).unwrap();
    registry::touch(&shop).unwrap();

    // Moved while a program still has it open, and found by several at once.
    fs::rename(&shop, &moved).unwrap();
    assert!(registry::add(&moved).unwrap());
    thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| assert_eq!(texts(&Store::open(&moved).unwrap()), ["Keep it"]));
        }
    });
    store.add_note(&note("Late")).unwrap();
    drop(store);
    assert_eq!(texts(&Store::open(&moved).unwrap()).len(), 2);
    let roots: Vec<_> = registry::list().unwrap().into_iter().map(|project| project.root).collect();
    assert_eq!(roots, std::slice::from_ref(&moved));
    assert_eq!(fs::read_dir(data.join("projects")).unwrap().count(), 1);

    // A new folder where the old one was is another project.
    fs::create_dir(&shop).unwrap();
    assert!(texts(&Store::open(&shop).unwrap()).is_empty());

    // A copy made while the original is there is another project too, also once the original goes.
    let copy = base.join("copy");
    fs::create_dir_all(copy.join(".git")).unwrap();
    assert!(texts(&Store::open(&copy).unwrap()).is_empty());
    fs::remove_dir_all(&copy).unwrap();

    // One without Git is found from inside, also by what only looks.
    let (plain, renamed) = (base.join("plain"), base.join("renamed"));
    fs::create_dir_all(plain.join("deep")).unwrap();
    Store::open(&plain).unwrap().add_note(&note("Plain")).unwrap();
    registry::touch(&plain).unwrap();
    fs::rename(&plain, &renamed).unwrap();
    assert!(store::has_memory(&renamed) && !store::has_memory(&base));
    assert_eq!(registry::project_above(&renamed.join("deep")), Some(renamed.clone()));
    assert_eq!(texts(&Store::open(&renamed).unwrap()), ["Plain"]);
    fs::remove_dir_all(&renamed).unwrap();

    // A forgotten one stays forgotten under its new name, until it is asked for.
    let (gone, gone2) = (base.join("gone"), base.join("gone2"));
    fs::create_dir_all(gone.join(".git")).unwrap();
    Store::open(&gone).unwrap().add_note(&note("Gone")).unwrap();
    let id = registry::touch(&gone).unwrap().id;
    registry::remove(&id).unwrap();
    fs::rename(&gone, &gone2).unwrap();
    assert!(registry::is_ignored(&gone2).unwrap() && !registry::add(&gone2).unwrap());
    let store = Store::open(&gone2).unwrap();
    assert!(registry::is_ignored(&gone2).unwrap());
    registry::touch(&gone2).unwrap();
    assert!(!registry::is_ignored(&gone2).unwrap());
    assert_eq!(texts(&store), ["Gone"]);
    drop(store);
    registry::remove(&store::project_id(&gone2)).unwrap();
    fs::remove_dir_all(&gone2).unwrap();
    fs::remove_dir_all(store::db_path(&base.join("gone2")).unwrap().parent().unwrap()).unwrap();

    // Two memories that match are a guess, so neither is taken; both stay.
    let (first, second) = (base.join("first"), base.join("second"));
    fs::create_dir(&first).unwrap();
    Store::open(&first).unwrap().add_note(&note("First")).unwrap();
    let home = store::db_path(&first).unwrap().parent().unwrap().to_owned();
    let twin = home.with_file_name("0123456789abcdef");
    fs::create_dir(&twin).unwrap();
    for file in ["memory.db", "folder.json"] {
        fs::copy(home.join(file), twin.join(file)).unwrap();
    }
    fs::rename(&first, &second).unwrap();
    assert!(texts(&Store::open(&second).unwrap()).is_empty());
    assert!(home.join("memory.db").is_file() && twin.join("memory.db").is_file());
    fs::remove_dir_all(&second).unwrap();

    // Damaged lists mend themselves, with the folders that have a memory.
    fs::write(data.join("registry.json"), "[{").unwrap();
    fs::write(data.join("ignored.json"), "[{").unwrap();
    assert!(!registry::is_ignored(&moved).unwrap());
    assert_eq!(registry::list().unwrap().len(), 2);

    // A memory from a newer version is left as it is, and nobody is told to move it away.
    let db = store::db_path(&moved).unwrap();
    let store = Store::open(&moved).unwrap();
    store.conn.execute_batch("PRAGMA user_version = 99").unwrap();
    let error = format!("{:#}", Store::open(&moved).err().unwrap());
    assert!(error.contains("update Memorie") && !error.contains("move it away"), "{error}");
    drop(store);

    // A damaged one is set aside whole, once, and a new one starts.
    fs::write(&db, "not a database, but long enough to be read as the start of one".repeat(100)).unwrap();
    thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| Store::open(&moved).unwrap().add_note(&note("After")).unwrap());
        }
    });
    assert_eq!(texts(&Store::open(&moved).unwrap()), ["After"]);
    let aside = fs::read_dir(db.parent().unwrap())
        .unwrap()
        .filter(|file| file.as_ref().unwrap().file_name().to_string_lossy().ends_with(".db"))
        .count();
    assert_eq!(aside, 2);
    assert_eq!(fs::metadata(&db).unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn a_full_disk_loses_only_the_last_change() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_at(&dir.path().join("memory.db"), dir.path()).unwrap();
    store.add_note(&note("Before")).unwrap();
    let pages: i64 = store.conn.query_row("PRAGMA page_count", [], |row| row.get(0)).unwrap();
    store.conn.query_row(&format!("PRAGMA max_page_count = {pages}"), [], |_| Ok(())).unwrap();
    let error = store.add_note(&note(&"x".repeat(500_000))).unwrap_err();
    assert!(error.to_string().contains("disk is full"), "{error:#}");
    store.conn.query_row("PRAGMA max_page_count = 100000", [], |_| Ok(())).unwrap();
    store.add_note(&note("After")).unwrap();
    assert_eq!(store.notes(None).unwrap().len(), 2);
}

#[test]
fn a_busy_memory_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("memory.db");
    let (one, two) = (Store::open_at(&db, dir.path()).unwrap(), Store::open_at(&db, dir.path()).unwrap());
    two.conn.busy_timeout(std::time::Duration::from_millis(20)).unwrap();
    one.conn.execute_batch("BEGIN IMMEDIATE").unwrap();
    let error = two.add_note(&note("Busy")).unwrap_err();
    assert!(error.to_string().contains("another process"), "{error:#}");
    one.conn.execute_batch("COMMIT").unwrap();
    two.add_note(&note("Free")).unwrap();
}

#[test]
fn who_has_something_to_save_outlasts_a_long_write() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("memory.db");
    let (one, two) = (Store::open_at(&db, dir.path()).unwrap(), Store::open_at(&db, dir.path()).unwrap());
    let second = std::time::Duration::from_secs(1);
    two.conn.busy_timeout(second).unwrap();
    one.conn.execute_batch("BEGIN IMMEDIATE").unwrap();
    thread::scope(|scope| {
        scope.spawn(move || two.touch_session("s", "claude").unwrap());
        thread::sleep(second * 2);
        one.conn.execute_batch("COMMIT").unwrap();
    });
    let store = Store::open_at(&db, dir.path()).unwrap();
    assert_eq!(store.sessions().unwrap().len(), 1);
}
