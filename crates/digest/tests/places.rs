//! Which project a command line belongs to, and which passes close an error.

use digest::{homes, judge, record_run, record_run_from};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
use store::{Store, registry};

/// Runs a test again in a process with its own home and data folders.
fn alone(name: &str) -> Option<PathBuf> {
    if let Some(home) = env::var_os("MEMORIE_TEST_PLACES") {
        return Some(PathBuf::from(home));
    }
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().canonicalize().unwrap();
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env("MEMORIE_TEST_PLACES", &home)
        .env("HOME", &home)
        .env("MEMORIE_HOME", home.join("data"))
        .env_remove("NOT_SET")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    None
}

fn project(home: &Path, name: &str, files: &[&str]) -> Store {
    let root = home.join(name);
    fs::create_dir_all(root.join(".git")).unwrap();
    for file in files {
        fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        fs::write(root.join(file), "x\n").unwrap();
    }
    registry::touch(&root).unwrap();
    Store::open(&root).unwrap()
}

#[test]
fn the_folder_of_a_check_decides_its_project() {
    let Some(home) = alone("the_folder_of_a_check_decides_its_project") else { return };
    let (chat, other) = (home.join("my chat"), home.join("other repo"));
    project(&home, "my chat", &["web/a.ts"]);
    project(&home, "other repo", &["crates/a/src/lib.rs"]);
    fs::create_dir_all(home.join("unknown/.git")).unwrap();
    let nested = chat.join("copy");
    fs::create_dir_all(nested.join(".git")).unwrap();
    fs::create_dir_all(chat.join("part")).unwrap();
    fs::write(chat.join("part/.git"), "gitdir: ../.git/modules/part\n").unwrap();

    let full = other.display();
    let here = || vec![Some(chat.clone())];
    let there = || vec![Some(other.clone())];
    for (cmd, wanted) in [
        ("cargo test", here()),
        ("cd web && npx tsc", here()),
        ("cd part && cargo test", here()),
        ("cd ~/'other repo' && cargo test", there()),
        ("cd ~/other\\ repo && cargo test 2>&1 | tail -5", there()),
        ("cd \"$HOME/other repo\" && cargo test", there()),
        ("cd \"${HOME}/other repo/crates/a\"; cargo test", there()),
        (&format!("cd '{full}' && cargo test"), there()),
        ("cd '../other repo' && cargo test", there()),
        ("cd web && cd ../../'other repo' && cargo test", there()),
        ("cd ~/unknown && ls; cd ~/'other repo' && cargo test", there()),
        ("cd ~/'other repo' && ls && cd - && cargo test", here()),
        ("(cd ~/'other repo' && ls) && cargo test", here()),
        ("(cd ~/'other repo' && cargo test)", there()),
        ("pushd ~/unknown && ls && popd && cargo test", here()),
        ("R=~/'other repo'; cd \"$R\" && cargo test", there()),
        ("cd ~/'other repo'/crates/a && cd \"$(git rev-parse --show-toplevel)\" && cargo test", there()),
        ("cd ~/'other repo' || exit 1; cargo test", there()),
        ("bash -lc 'cd ~/\"other repo\" && cargo test'", there()),
        ("cargo test --manifest-path ~/'other repo'/Cargo.toml", there()),
        ("cargo test --manifest-path=../'other repo'/Cargo.toml", there()),
        ("pnpm -C ~/'other repo' test", there()),
        ("make -C ~/'other repo' test", there()),
        // Not a project anybody knows, or a folder the command does not say.
        ("cd ~/unknown && cargo test", vec![None]),
        ("cd ~/nothing-here && cargo test", vec![None]),
        ("cd copy && cargo test", vec![None]),
        ("cd \"$(mktemp -d)\" && cargo test", vec![None]),
        ("D=$(mktemp -d) && cd $D/x && cargo test", vec![None]),
        ("cd $NOT_SET/x && cargo test", vec![None]),
        ("for d in a b; do cd $d && cargo test; done", vec![None]),
        ("cargo test && cd ~/'other repo' && cargo test", vec![Some(chat.clone()), Some(other.clone())]),
        ("cd ~/'other repo' && ls", vec![]),
    ] {
        assert_eq!(homes(cmd, &chat, &chat), wanted, "{cmd}");
    }
    // The folder the agent reports may be the one where the command ended.
    assert_eq!(homes("cd web && npx tsc", &chat.join("web"), &chat), here());
    assert_eq!(homes("cargo test", &other, &chat), there());
}

const FAILED: &str = "thread 'cart::empty' panicked at crates/a/src/lib.rs:7:5:\nassertion failed: total == 0\n\
                      test cart::empty ... FAILED\ntest result: FAILED. 1 passed; 1 failed; 0 ignored\n";

/// Whether the error that `failed` shows is closed by a pass of `pass`.
fn closes(failed: &str, pass: &str, output: &str, ok: Option<bool>) -> bool {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap().join("app");
    fs::create_dir_all(root.join("crates/a/src")).unwrap();
    fs::write(root.join("crates/a/src/lib.rs"), "x\n").unwrap();
    let store = Store::open_at(&dir.path().join("data/memory.db"), &root).unwrap();
    let here = root.to_str().unwrap();
    let run = |cmd: &str, out: &str, ok| record_run(&store, "s", "claude", &cmd.replace("HERE", here), out, ok).unwrap();
    assert_eq!(run(failed, FAILED, Some(false)).new_errors.len(), 1, "{failed}");
    !run(pass, output, ok).closed.is_empty()
}

#[test]
fn a_whole_suite_that_passes_closes_what_it_covers() {
    for (failed, pass) in [
        ("cargo test -p a cart", "cargo test --workspace"),
        ("cargo test -p a --test cart -- --exact empty", "cargo test --workspace --locked --no-fail-fast"),
        ("cargo test --workspace --locked", "cargo test --workspace"),
        ("cargo test --lib", "cargo test"),
        // Only one check of its line could give the error of a test.
        ("cargo test -p a && cargo clippy", "cargo test --workspace"),
        ("cargo test -p a cart::empty", "cargo test -p a -p b"),
        ("cargo test -p a", "cd HERE && cargo test --workspace > $O"),
        ("cd HERE && cargo test -p a", "cargo test --workspace >log 2>&1 && cargo clippy"),
        ("cd . && cargo test --workspace > $O", "cd HERE && cargo test --workspace"),
        ("cargo test -p a", "cd HERE; cargo test --workspace"),
        ("cargo test -p a", "S=/x\ncd HERE || exit 1\ncargo test --workspace"),
        ("(cd crates/a && cargo test cart)", "cd crates/a && cargo test"),
        ("git diff crates/store && nice cargo clippy -j 5 --workspace --all-targets --locked && date", "cargo clippy --workspace --all-targets --locked"),
        ("cargo clippy -p a", "cargo clippy --workspace --all-targets"),
        ("cargo check -p a --tests", "cargo clippy --workspace --all-targets -- -D warnings"),
        ("cargo clippy -- -D warnings", "cargo clippy --all-targets -- -D warnings"),
        // Compiled apart, and run from a variable.
        ("o=$(nice cargo test -j 4 -p a --test cart --no-run 2>&1) && grep Executable <<<\"$o\"; ./cart", "cargo test --workspace --locked"),
        // The same as versions up to 0.1.4 kept it.
        ("'o=$(nice' cargo test -j 4 -p a --test cart --no-run 2>&1) && grep Executable '<<'", "cargo test --workspace --locked"),
        ("pytest tests/test_cart.py::test_empty -x", "pytest"),
        ("python -m pytest -k empty", "pytest -q"),
        ("pytest tests/unit/test_cart.py", "pytest tests"),
        ("go test ./cart -run Empty", "go test ./..."),
        ("npx vitest run src/cart.test.ts", "npx vitest run"),
        ("npm test -- src/cart.test.ts", "npm test"),
        ("node --test src/cart.test.js", "node --test"),
        ("node --test --test-name-pattern=empty", "node --test"),
    ] {
        assert!(closes(failed, pass, "", Some(true)), "{failed} <- {pass}");
    }
}

/// Agents write files and check them in one command.
#[test]
fn a_check_after_a_file_written_in_the_same_command_is_read() {
    let write = "cat > src/a.py <<'EOF'\n\"\"\"It's a file; cargo test (not run) \"\"\"\nx = 1 << 3\nEOF\ncat >> t.py <<-\"END\"\n\tcargo test\n\tEND\n";
    let ran = "Ran 4 tests in 0.000s\n\nOK\n?? src/a.py\n";
    assert!(!digest::judge(write, ran, Some(true)).is_check, "nothing ran");
    assert_eq!(digest::run_names(write), (vec![], false));

    let line = format!("{write}python3 run_tests.py export 2>&1 | tail -4; git status --short");
    assert_eq!(digest::run_names(&line).0, ["python3 run_tests.py export"]);
    assert_eq!(digest::judge(&line, ran, Some(true)).ok, Some(true));
    assert_eq!(digest::judge(&line, "?? src/a.py\n", Some(true)).ok, None, "the status is of git");
    assert_eq!(digest::judge(&format!("{write}npm test"), "", Some(true)).ok, Some(true));
    let both = format!("{write}python3 build.py; python3 run_tests.py");
    assert_eq!(digest::judge(&both, ran, Some(true)).ok, None, "one of two");
    let hidden = format!("{write}cargo test 2>&1 | grep ok; git status");
    assert_eq!(digest::judge(&hidden, "test result: ok. 3 passed; 0 failed; 0 ignored\n", Some(true)).ok, None);

    let pass = format!("{write}cargo test --workspace");
    assert!(closes("cargo test -p a", &pass, "", Some(true)));
    assert!(closes(&format!("{write}cargo test -p a"), "cargo test --workspace", "", Some(true)));
    assert!(!closes("cargo test -p a", "cargo test --workspace && cat <<$END\nx\n", "", Some(true)), "its end is not known");
}

#[test]
fn an_unclear_or_partial_pass_closes_nothing() {
    for (failed, pass) in [
        ("cargo test --workspace", "cargo test"),
        ("cargo test --workspace", "cargo test -p a"),
        ("cargo test -p a", "cargo test -p b"),
        ("cargo test -p a", "cargo test"),
        ("cargo test -p a", "cargo test --workspace --exclude a"),
        ("cargo test -p a", "cargo test --workspace cart"),
        ("cargo test -p a", "cargo test --workspace -- --skip empty"),
        ("cargo test -p a", "cargo test --workspace --no-run"),
        ("cargo test -p a", "cargo test --workspace --release"),
        ("cargo test -p a", "cargo test --workspace $ARGS"),
        ("cargo test -p a", "cargo build --workspace"),
        ("cargo test -p a -- --ignored", "cargo test --workspace"),
        ("cargo test -p a", "cd crates && cargo test --workspace"),
        ("cargo test -p a", "cd \"$(mktemp -d)\" && cargo test --workspace"),
        // The status belongs to something else.
        ("cargo test -p a", "cargo test --workspace; true"),
        ("cargo test -p a", "cargo test --workspace || true"),
        ("cargo test -p a", "test -f done || cargo test --workspace"),
        ("cargo test -p a", "(cargo test --workspace); true"),
        ("cargo test -p a", "(cargo test --workspace) || true"),
        ("cargo test -p a", "cargo test --workspace | tail -3"),
        ("cargo test -p a", "cargo test --workspace && python3 - <<'E'\nprint()\nE\ntrue"),
        ("cargo clippy -- -D warnings", "cargo clippy"),
        ("cargo clippy", "cargo clippy -- -A clippy::all"),
        ("cargo clippy --all-targets", "cargo clippy"),
        ("cargo clippy", "cargo clippy --tests"),
        ("cargo clippy", "cargo check"),
        ("cargo clippy", "cargo test"),
        ("cargo test", "cargo clippy --all-targets"),
        ("o=$(cargo test -p a --no-run) && cargo clippy <<<x", "cargo test --workspace"),
        ("pytest tests/test_cart.py", "pytest -k other"),
        ("pytest", "pytest tests"),
        ("go test ./cart", "go test ./other"),
        ("npm test -- src/cart.test.ts", "npm run lint"),
        ("node --test", "node --test src/cart.test.js"),
    ] {
        assert!(!closes(failed, pass, "", Some(true)), "{failed} <- {pass}");
    }
    // Tests that were only compiled so far, in a project or a package whose name says "check" or "build".
    let compiled = "    Finished `test` profile target(s) in 0.1s\n     Running tests/cart.rs\n";
    assert!(!closes("cargo test -p checker", "cargo test -p checker", compiled, None));
    assert!(!closes("cargo test -p a", "cd ../app && cargo test -p a --profile build", compiled, None));
    let passed = "test result: ok. 9 passed; 0 failed; 0 ignored\n";
    assert!(closes("cargo test -p a", "cargo test --workspace | tail -3", passed, Some(true)), "the output proves it");
    assert!(!closes("cargo test -p a", "cargo test --workspace | grep result", passed, Some(true)));
    assert!(!closes("cargo test -p a", "cargo test --workspace > $O; grep -c ok $O", passed, Some(true)));
}

#[test]
fn settings_of_pytest_may_leave_tests_out() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap().join("app");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("pytest.ini"), "[pytest]\naddopts = -m 'not slow'\n").unwrap();
    let store = Store::open_at(&dir.path().join("data/memory.db"), &root).unwrap();
    record_run(&store, "s", "claude", "pytest slow/test_a.py", FAILED, Some(false)).unwrap();
    assert!(record_run(&store, "s", "claude", "pytest", "1 passed in 0.1s", Some(true)).unwrap().closed.is_empty());
}

#[test]
fn a_command_is_kept_as_it_runs_from_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap().join("app");
    fs::create_dir_all(root.join("crates/a/src")).unwrap();
    fs::write(root.join("crates/a/src/lib.rs"), "x\n").unwrap();
    let store = Store::open_at(&dir.path().join("data/memory.db"), &root).unwrap();
    let inside = root.join("crates/a");
    let out = FAILED.replace("crates/a/", "");
    let report = record_run_from(&store, "s", &inside, "cargo test cart", &out, Some(false)).unwrap();
    let error = &report.new_errors[0];
    assert_eq!((error.path.as_deref(), error.command.as_str()), (Some("crates/a/src/lib.rs"), "cd crates/a && cargo test cart"));
    assert_eq!(record_run_from(&store, "s", &inside, "cargo test", "", Some(true)).unwrap().closed, [error.id]);
}

#[test]
fn paths_are_read_from_the_folder_of_the_check() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap().join("app");
    for file in ["web/src/a.ts", "tools/show.py"] {
        fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        fs::write(root.join(file), "x\n").unwrap();
    }
    let store = Store::open_at(&dir.path().join("data/memory.db"), &root).unwrap();
    let out = "src/a.ts(12,5): error TS2322: Limit is 10.\n";
    let report = record_run(&store, "s", "claude", "cd web && npx tsc; cd ../tools && python3 show.py", out, None).unwrap();
    assert_eq!(report.new_errors[0].path.as_deref(), Some("web/src/a.ts"));
}

#[test]
fn a_verdict_needs_no_memory() {
    assert_eq!(judge("cargo test", "", Some(true)).ok, Some(true));
    assert_eq!(judge("cargo test; true", FAILED, Some(true)).ok, Some(false));
    assert!(judge("cargo test", "", None).is_check && !judge("ls", "", None).is_check);
}

#[test]
fn errors_saved_in_the_wrong_project_are_repaired_once() {
    let Some(home) = alone("errors_saved_in_the_wrong_project_are_repaired_once") else { return };
    let chat = project(&home, "chat", &["src/a.rs"]);
    let other = project(&home, "other", &["tests/cart.rs", "tests/total.rs"]);
    let save = |command: &str, message: &str, path: Option<&str>| {
        let error = store::NewError {
            fingerprint: message.into(),
            message: message.into(),
            path: path.map(str::to_owned),
            line: Some(3),
            command: command.into(),
        };
        chat.record_error(&error).unwrap().0.id
    };
    let own = save("cargo test", "own", Some("src/a.rs"));
    let odd = save("cd $NOT_SET && cargo test", "unclear, but of this project", Some("src/a.rs"));
    save("cd ~/other && cargo test --test cart", "moved", Some("tests/cart.rs"));
    save("cd ~/other && cargo test --test cart", "moved", Some("tests/cart.rs"));
    save("cd ../other && cargo test --test total", "fixed since", Some("tests/total.rs"));
    save("cd ~/other && python3 show.py", "a script of one use", None);
    save("cd ~/other && cargo test", "its file is not there", Some("gone.rs"));
    save("D='$(mktemp' '-d)' && cd $D && cargo test", "a copy that is gone", Some("tests/cart.rs"));
    std::thread::sleep(std::time::Duration::from_millis(5));
    chat.add_run("s", "cd ~/other && cargo test --test total", Some(true)).unwrap();

    digest::repair(&chat).unwrap();
    let mut open: Vec<_> = chat.open_errors().unwrap().iter().map(|error| error.id).collect();
    open.sort();
    assert_eq!(open, [own, odd]);
    assert_eq!(chat.errors(None).unwrap().len(), 7, "nothing is lost");
    let there = other.open_errors().unwrap();
    assert_eq!(there.len(), 1, "{there:?}");
    assert_eq!((there[0].message.as_str(), there[0].seen), ("moved", 2));
    let before = chat.errors(None).unwrap().into_iter().find(|error| error.message == "moved").unwrap();
    assert_eq!((there[0].first_ts, there[0].last_ts), (before.first_ts, before.last_ts));
    assert_eq!(other.errors(Some("closed")).unwrap()[0].message, "fixed since");

    // It never runs again, and the moved error closes where it is now.
    let late = save("cd ~/other && cargo test", "late", Some("tests/cart.rs"));
    digest::repair(&chat).unwrap();
    assert!(chat.open_errors().unwrap().iter().any(|error| error.id == late));
    assert_eq!(record_run(&other, "s", "claude", "cargo test", "", Some(true)).unwrap().closed, [there[0].id]);
}
