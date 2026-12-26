//! A chat open in one project may run the checks of another; its outputs stay with the chat.

use digest::{record_run, settled};
use std::{fs, thread::sleep, time::{Duration, Instant}};
use store::{NewEvent, Store, registry};

#[test]
fn an_output_saved_in_the_project_of_the_chat_is_proof_too() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    // The only test of this file, so no other one reads the variable meanwhile.
    unsafe { std::env::set_var("MEMORIE_HOME", base.join("data")) };
    let (app, desk) = (base.join("app"), base.join("desk"));
    fs::create_dir_all(app.join("src")).unwrap();
    fs::create_dir_all(&desk).unwrap();
    fs::write(app.join("Cargo.toml"), "[package]\nname = \"app\"\n").unwrap();
    fs::write(app.join("src/lib.rs"), "#[test]\nfn it_sells() {}\n").unwrap();
    for root in [&app, &desk] {
        registry::add(root).unwrap();
    }
    let (memory, chat) = (Store::open(&app).unwrap(), Store::open(&desk).unwrap());
    let failed = "thread 'it_sells' panicked at src/lib.rs:2:1:\nassertion failed: false\n\ntest result: FAILED. 0 passed; 1 failed; 0 ignored\n";
    record_run(&memory, "s", "claude", "cargo test", failed, Some(false)).unwrap();
    assert_eq!(memory.open_errors().unwrap().len(), 1);
    sleep(Duration::from_millis(3));

    let command = format!("cd {} && cargo test | tail -3", app.display());
    record_run(&memory, "s", "claude", &command, "", None).unwrap();
    sleep(Duration::from_millis(3));
    let look = || settled(&memory, Instant::now() + Duration::from_secs(5)).unwrap().len();
    assert_eq!(look(), 0, "nobody saved how it ended");
    let body = format!("$ {command}\ntest result: ok. 1 passed; 0 failed; 0 ignored\n");
    let event = NewEvent { session: "s".into(), agent: "claude".into(), kind: "tool".into(), tool: Some("Bash".into()), title: "x".into(), body, path: None };
    chat.add_event(&event).unwrap();
    record_run(&memory, "s", "claude", &command, "", None).unwrap();
    assert_eq!(look(), 1);
}
