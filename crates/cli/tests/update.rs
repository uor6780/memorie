//! `memorie update` from a build, which must never replace anything.

use std::{path::Path, process::{Command, Output}};

fn run(home: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_memorie"));
    command.arg("update").args(args).env("HOME", home).env("MEMORIE_HOME", home.join("data"));
    command.output().unwrap()
}

#[test]
fn the_automatic_one_is_silent_and_never_fails() {
    let home = tempfile::tempdir().unwrap();
    for args in [&["--auto"][..], &["--auto", "--wrong"]] {
        let done = run(home.path(), args);
        assert!(done.status.success() && done.stdout.is_empty() && done.stderr.is_empty(), "{done:?}");
    }
    assert!(!home.path().join("data").exists());
}

#[test]
fn the_choice_is_kept_and_a_build_does_not_update() {
    let home = tempfile::tempdir().unwrap();
    let mark = home.path().join("data/update.off");
    assert!(run(home.path(), &["--off"]).status.success() && mark.exists());
    assert!(run(home.path(), &["--on"]).status.success() && !mark.exists());
    assert!(run(home.path(), &["--on"]).status.success());
    assert!(!run(home.path(), &["--on", "--off"]).status.success());
    let done = run(home.path(), &[]);
    assert!(!done.status.success() && String::from_utf8_lossy(&done.stderr).contains("does not update itself"), "{done:?}");
}
