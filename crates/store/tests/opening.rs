//! Many threads and processes opening and closing one memory in the same moment.

use std::{env, path::PathBuf, process::Command, thread};
use store::{NewEvent, Store};

const PLACE: &str = "MEMORIE_TEST_OPENING";

/// Opens, reads, writes and closes, so that the last one out keeps removing SQLite's side files under the others.
fn work(home: &std::path::Path, turns: usize) -> Vec<String> {
    let mut failed = Vec::new();
    for turn in 0..turns {
        let done = Store::open_at(&home.join("db/memory.db"), home).and_then(|store| {
            store.open_errors()?;
            if turn % 3 == 0 {
                store.add_event(&NewEvent { session: "s".into(), kind: "tool".into(), body: "x".into(), ..NewEvent::default() })?;
            }
            Ok(())
        });
        if let Err(error) = done {
            failed.push(format!("{error:#}"));
        }
    }
    failed
}

fn many_threads(home: &std::path::Path, threads: usize, turns: usize) -> Vec<String> {
    thread::scope(|scope| {
        let all: Vec<_> = (0..threads).map(|_| scope.spawn(|| work(home, turns))).collect();
        all.into_iter().flat_map(|one| one.join().unwrap()).collect()
    })
}

/// Only a helper: the test below starts this one in other processes.
#[test]
fn one_of_many_processes() {
    if let Some(home) = env::var_os(PLACE) {
        let failed = many_threads(&PathBuf::from(home), 4, 40);
        assert!(failed.is_empty(), "{} failed, such as: {}", failed.len(), failed[0]);
    }
}

#[test]
fn a_memory_opened_by_many_at_once_never_fails() {
    let dir = tempfile::tempdir().unwrap();
    let all: Vec<_> = (0..8)
        .map(|_| {
            let mut one = Command::new(env::current_exe().unwrap());
            one.args(["--exact", "one_of_many_processes"]).env(PLACE, dir.path());
            one.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap()
        })
        .collect();
    let failed: Vec<String> = all
        .into_iter()
        .filter_map(|one| {
            let done = one.wait_with_output().unwrap();
            (!done.status.success()).then(|| String::from_utf8_lossy(&done.stdout).into_owned() + &String::from_utf8_lossy(&done.stderr))
        })
        .collect();
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}
