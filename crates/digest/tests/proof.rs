//! When one check of a line, or what was recorded before, proves that an error is gone.

use digest::{record_run, settled};
use std::{fs, thread::sleep, time::{Duration, Instant}};
use store::{ErrorRow, FileRow, NewEvent, Store};
use tempfile::TempDir;

const TEST: &str = "thread 'cart::empty_cart' panicked at crates/a/src/lib.rs:7:5:\nassertion failed: false\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored\n";
const CODE: &str = "error[E0433]: cannot find module or crate `libc` in this scope\n --> crates/a/src/lib.rs:2:5\n\nerror: could not compile `a` (lib)\n";
const PASSED: &str = "    Finished `test` profile [unoptimized] target(s) in 1.0s\ntest result: ok. 9 passed; 0 failed; 0 ignored\n";

struct Project {
    store: Store,
    _dir: TempDir,
}

fn project() -> Project {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap().join("app");
    for (path, text) in [
        ("Cargo.toml", "[workspace]\nmembers = [\"crates/*\"]\n"),
        ("crates/a/Cargo.toml", "[package]\nname = \"a\"\n"),
        ("crates/a/src/lib.rs", "use libc::x;\nmod cart {\n    #[test]\n    fn empty_cart() {}\n}\n"),
        ("crates/a/tests/shop.rs", "#[test]\nfn it_sells() {}\n"),
        ("crates/b/Cargo.toml", "[package]\nname = \"b\"\n"),
        ("crates/b/src/lib.rs", "\n"),
    ] {
        fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
        fs::write(root.join(path), text).unwrap();
    }
    let store = Store::open_at(&dir.path().join("data/memory.db"), &root).unwrap();
    for path in ["crates/a/src/lib.rs", "crates/a/tests/shop.rs", "crates/b/src/lib.rs"] {
        store.upsert_file(&FileRow { path: path.into(), hash: "x".into(), ..FileRow::default() }).unwrap();
    }
    Project { store, _dir: dir }
}

impl Project {
    fn run(&self, cmd: &str, out: &str, ok: Option<bool>) -> usize {
        sleep(Duration::from_millis(3));
        let closed = record_run(&self.store, "s", "claude", cmd, out, ok).unwrap().closed.len();
        sleep(Duration::from_millis(3));
        closed
    }

    fn settled(&self) -> Vec<(ErrorRow, String)> {
        settled(&self.store, Instant::now() + Duration::from_secs(5)).unwrap()
    }
}

fn closes(failed: (&str, &str), pass: &str, out: &str, ok: Option<bool>) -> bool {
    let p = project();
    p.run(failed.0, failed.1, Some(false));
    assert_eq!(p.store.open_errors().unwrap().len(), 1, "{failed:?}");
    p.run(pass, out, ok) > 0
}

#[test]
fn a_piped_filtered_or_joined_pass_closes() {
    let failed = ("git status; cargo test -p a --locked && cargo clippy", TEST);
    for (pass, out) in [
        ("cargo test --workspace > $S/t.log 2>&1; echo \"exit $?\"; tail -1 $S/t.log; cargo clippy", "exit 0\nx\nerror: other\n"),
        ("o=$(cargo test --workspace 2>&1); echo done $?; git status", "done 0\n"),
        ("cargo test --workspace --locked 2>&1 | grep -E '^test result|^error|panicked'; git status", PASSED),
        ("cargo test --workspace 2>&1 | grep -nE 'test result|error'; git status", "12:test result: ok. 9 passed; 0 failed; 0 ignored\n"),
        ("cargo test --workspace > t.log 2>&1; grep -E 'FAILED|^error' t.log; grep 'test result' t.log; cargo clippy", PASSED),
        ("cargo test --locked --workspace > t.log 2>&1; awk '/^test result/{p+=$4;f+=$6}END{print p\" passed \"f\" failed\"}' t.log; grep -E 'FAILED|panicked|^error' t.log; git diff", "9 passed 0 failed\n"),
        ("o=$(cargo test --workspace 2>&1) && tail -5 <<<\"$o\" || grep -A30 -E 'FAIL|rror|panic' <<<\"$o\"; git status", PASSED),
        ("cargo test --workspace 2>&1 | tail -5; cargo clippy --workspace 2>&1 | tail -3", PASSED),
        // The same test alone, by its name.
        ("cargo test -p a empty_cart", PASSED),
        // Everything ran, and only another test failed.
        (
            "cargo test --workspace --no-fail-fast",
            "test shop ... FAILED\n---- shop stdout ----\nthread 'shop' panicked at crates/b/src/lib.rs:1:1:\nx\n\ntest result: FAILED. 9 passed; 1 failed; 0 ignored\nerror: 1 target failed:\n    `-p b --lib`\n",
        ),
    ] {
        assert!(closes(failed, pass, out, None), "{pass}");
        assert!(!closes(("cargo test -p a --release", TEST), pass, out, None), "other code was tested: {pass}");
    }
}

#[test]
fn a_file_that_compiled_afterwards_has_no_compile_error() {
    let failed = ("cat x; cargo clippy --workspace --all-targets --locked", CODE);
    for (pass, out) in [
        ("cargo test --workspace", TEST),
        ("cargo test -p a other_name", PASSED),
        ("cargo clippy --workspace --all-targets -- -D warnings 2>&1 | tail -3; git status", "    Finished `dev` profile target(s) in 2s\n"),
        ("cargo test -p a", TEST),
        ("o=$(cargo test --workspace 2>&1); tail -5 <<<\"$o\"", PASSED),
    ] {
        assert!(closes(failed, pass, out, None), "{pass}");
    }
    assert!(closes(("{ o=$(nice cargo test -p a 2>&1); echo \"$o\"; cargo check; }", CODE), "cargo test -p a", TEST, None));
    for (pass, out) in [
        ("cargo test --workspace", "error[E0308]: mismatched types\n --> crates/b/src/lib.rs:1:1\n\nerror: could not compile `b`\n"),
        ("cargo test -p b", TEST),
        ("cargo test -p a --test shop", PASSED),
        ("cargo build --workspace", "    Finished `dev` profile target(s) in 2s\n"),
        ("cargo test --workspace --features x", PASSED),
    ] {
        assert!(!closes(failed, pass, out, None), "{pass}");
    }
}

#[test]
fn what_may_hide_a_failure_proves_nothing() {
    for (pass, out) in [
        ("cargo test --workspace 2>&1 | grep 'test result: ok'; git status", PASSED),
        ("cargo test --workspace 2>&1 | grep 'test result'; git status", PASSED),
        ("cargo test --workspace 2>&1 | head -5; git status", PASSED),
        ("cargo test --workspace 2>/dev/null | tail -4; git status", PASSED),
        ("cargo test --workspace > t.log 2>&1; grep -c 'test result: ok' t.log; git status", PASSED),
        ("(cargo test --workspace) > t.log 2>&1; cargo test -p b", PASSED),
        ("cargo test --workspace > t.log 2>&1; cargo test -p b", PASSED),
        ("cargo test --workspace 2>&1 | tail -5; echo exit $?; git status", "x\nexit 0\n"),
        ("cargo test --workspace; echo exit $?; git status", "exit 101\n"),
        ("cargo test --workspace; echo $?; ls | wc -l", "0\n"),
        ("cargo test --workspace & echo exit $?", "exit 0\n"),
        ("[ -f x ] || cargo test --workspace; echo exit $?", "exit 0\n"),
        ("cargo test -p b; echo exit $?; cargo test --workspace; echo exit $?", "exit 0\nexit 101\n"),
        ("timeout 60 cargo test --workspace 2>&1 | grep -E 'test result|^error'; git status", PASSED),
        ("cargo test --workspace; git status", "test result: ok. 9 passed; 0 failed\n\nCommand timed out after 2m\n"),
        ("cargo test --workspace", "Command running in background with ID: x1\n"),
        ("cargo test --workspace --no-fail-fast", "test result: FAILED. 9 passed; 2 failed; 0 ignored\n---- shop stdout ----\nerror: 1 target failed:\n"),
        ("cargo test --workspace", "---- shop stdout ----\ntest result: FAILED. 9 passed; 1 failed; 0 ignored\nerror: test failed, to rerun pass `-p b`\n"),
        ("cargo test -p b empty_cart", PASSED),
        ("cargo test -p a another_name", PASSED),
        ("cargo test -p a --test shop", PASSED),
        ("cat old.log", PASSED),
        ("o=$(cargo test --workspace 2>&1); grep 'test result: ok' <<<\"$o\"", PASSED),
        ("o=$(nice cargo test --workspace 2>&1); grep 'test result: ok' <<<\"$o\"", PASSED),
        ("cargo test --workspace > t.log 2>&1; grep 'test result: ok' t.log", PASSED),
    ] {
        let ok = out.contains("background").then_some(true);
        assert!(!closes(("cargo test -p a", TEST), pass, out, ok), "{pass}");
    }
    // The test of another package that panics in this file is not run by the tests of this package.
    let far = TEST.replace("empty_cart", "buys_from_b");
    assert!(!closes(("cargo test --workspace", &far), "cargo test -p a", PASSED, None));
    // A lint is not an error of the compiler.
    let lint = CODE.replace("error[E0433]: cannot find module or crate `libc` in this scope", "error: this loop never ends");
    assert!(!closes(("cargo clippy --workspace --all-targets", &lint), "cargo test --workspace", PASSED, None));
}

#[test]
fn an_error_that_returns_after_a_proof_counts_as_such() {
    let p = project();
    p.run("cargo test -p a", TEST, Some(false));
    assert_eq!(p.run("cargo test --workspace 2>&1 | tail -5; git status", PASSED, None), 1);
    p.run("cargo test -p a", TEST, Some(false));
    let open = p.store.open_errors().unwrap();
    assert_eq!((open.len(), open[0].reopened), (1, 1));
    assert!(p.settled().is_empty(), "the pass came before");
}

#[test]
fn what_no_longer_exists_has_no_errors() {
    let p = project();
    let file = p.store.root.join("crates/a/src/lib.rs");
    p.run("cargo test -p a", TEST, Some(false));
    p.run("cargo build", CODE, Some(false));
    assert!(p.settled().is_empty(), "both are there");
    fs::write(&file, "mod cart {}\n").unwrap();
    let found = p.settled();
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().any(|(_, why)| why == "`libc` is no longer in crates/a/src/lib.rs"));
    assert!(found.iter().any(|(_, why)| why == "the test empty_cart no longer exists"));
    // It moved, or a macro may make it.
    fs::write(p.store.root.join("crates/b/src/lib.rs"), "fn empty_cart() {}\n").unwrap();
    assert_eq!(p.settled().len(), 1);
    fs::write(p.store.root.join("crates/b/src/lib.rs"), "\n").unwrap();
    fs::write(&file, "macro_rules! tests { () => {} }\n").unwrap();
    assert_eq!(p.settled().len(), 1);
    // A file that is somewhere else may be the one meant.
    fs::remove_file(&file).unwrap();
    assert!(p.settled().is_empty());
    for path in ["crates/a/src/lib.rs", "crates/b/src/lib.rs"] {
        p.store.conn.execute("DELETE FROM files WHERE path = ?1", [path]).unwrap();
    }
    assert_eq!(p.settled().len(), 2);
}

/// Older versions left these undecided, with the output saved beside.
#[test]
fn old_runs_are_read_again() {
    let p = project();
    p.run("cargo test -p a", TEST, Some(false));
    let command = "cd . && cargo test --workspace > t.log 2>&1\necho \"exit $?\"\ngit status";
    let save = |output: &str| {
        sleep(Duration::from_millis(3));
        let body = format!("$ {command}\n{output}");
        p.store
            .add_event(&NewEvent { session: "s".into(), agent: "claude".into(), kind: "tool".into(), tool: Some("Bash".into()), title: "x".into(), body, path: None })
            .unwrap();
        p.store.add_run("s", "cd . && cargo test --workspace > t.log && git status", None).unwrap();
    };
    save("exit 101\nclean\n");
    assert!(p.settled().is_empty());
    save("exit 0\nclean\n");
    assert_eq!(p.settled().len(), 1);
    assert_eq!(p.store.open_errors().unwrap().len(), 1, "it only looks");
}
