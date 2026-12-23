use digest::{RunReport, finish_gate, record_run};
use std::{fs, thread::sleep, time::{Duration, Instant}};
use store::{ErrorRow, NewEvent, Store};
use tempfile::TempDir;

struct Project {
    store: Store,
    _dir: TempDir,
}

fn project(files: &[&str]) -> Project {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap().join("app");
    fs::create_dir_all(&root).unwrap();
    for file in files {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x\n").unwrap();
    }
    let store = Store::open_at(&dir.path().join("data/memory.db"), &root).unwrap();
    Project { store, _dir: dir }
}

impl Project {
    fn run(&self, cmd: &str, out: &str, ok: Option<bool>) -> RunReport {
        sleep(Duration::from_millis(3));
        let report = record_run(&self.store, "s1", "claude", cmd, out, ok).unwrap();
        sleep(Duration::from_millis(3));
        report
    }

    fn edit(&self, path: &str) {
        self.store.record_edit("s1", "claude", path, None).unwrap();
    }

    fn prompt(&self) {
        sleep(Duration::from_millis(3));
        let event = NewEvent {
            session: "s1".into(),
            agent: "claude".into(),
            kind: "prompt".into(),
            title: "prompt".into(),
            body: "do it".into(),
            ..NewEvent::default()
        };
        self.store.add_event(&event).unwrap();
    }

    fn gate(&self, turn: &str) -> Option<String> {
        finish_gate(&self.store, "s1", turn).unwrap()
    }
}

fn places(errors: &[ErrorRow]) -> Vec<(&str, i64)> {
    errors.iter().map(|e| (e.path.as_deref().unwrap_or("-"), e.line.unwrap_or(0))).collect()
}

const RUSTC: &str = "   Compiling app v0.1.0 (/work/app)
error[E0308]: mismatched types
  --> src/main.rs:12:18
   |
12 |     let n: u32 = \"a\";
   |            ---   ^^^ expected `u32`, found `&str`

error: expected `;`, found `}`
 --> src/lib.rs:3:9

For more information about this error, try `rustc --explain E0308`.
error: could not compile `app` (bin \"app\") due to 2 previous errors
";

#[test]
fn reads_rustc() {
    let p = project(&["src/main.rs", "src/lib.rs"]);
    let report = p.run("cargo build", RUSTC, None);
    assert_eq!(report.ok, Some(false));
    assert_eq!(places(&report.new_errors), [("src/main.rs", 12), ("src/lib.rs", 3)]);
    assert_eq!(report.new_errors[0].message, "[E0308] mismatched types");
}

#[test]
fn reads_rust_panics() {
    let p = project(&["src/parser.rs"]);
    let out = "running 1 test\ntest tests::order ... FAILED\n\nthread 'tests::order' (77) panicked at src/parser.rs:88:9:\nassertion `left == right` failed\n  left: 3\n right: 4\nnote: run with `RUST_BACKTRACE=1`\n\ntest result: FAILED. 0 passed; 1 failed; 0 ignored\n\nerror: test failed, to rerun pass `--lib`\n";
    let report = p.run("cargo test", out, None);
    assert_eq!(places(&report.new_errors), [("src/parser.rs", 88)]);
    assert_eq!(report.new_errors[0].message, "tests::order: assertion `left == right` failed left: 3 right: 4");
}

#[test]
fn reads_typescript_and_lint() {
    let p = project(&["src/a.ts", "src/b.tsx"]);
    let out = "src/a.ts(12,5): error TS2322: Type 'string' is not assignable to type 'number'.\n\u{1b}[96msrc/b.tsx\u{1b}[0m:\u{1b}[93m7\u{1b}[0m:\u{1b}[93m1\u{1b}[0m - \u{1b}[91merror\u{1b}[0m\u{1b}[90m TS2304: \u{1b}[0mCannot find name 'foo'.\n\nFound 2 errors in 2 files.\n";
    assert_eq!(places(&p.run("npx tsc --noEmit", out, None).new_errors), [("src/a.ts", 12), ("src/b.tsx", 7)]);

    let absolute = p.store.root.join("src/a.ts");
    let out = format!("\n{}\n  3:10  error    'x' is defined but never used  no-unused-vars\n  9:1   warning  Unexpected console statement   no-console\n\n✖ 2 problems (1 error, 1 warning)\n", absolute.display());
    let report = p.run("npx eslint src", &out, Some(false));
    assert_eq!(places(&report.new_errors), [("src/a.ts", 3)]);
    assert_eq!(report.new_errors[0].message, "'x' is defined but never used no-unused-vars");
}

#[test]
fn reads_python_tools() {
    let p = project(&["tests/test_cart.py", "app/cart.py", "main.py"]);
    let out = "============================= test session starts ==============================\ncollected 2 items\n\ntests/test_cart.py .F                                                    [100%]\n\n=================================== FAILURES ===================================\n__________________________________ test_total __________________________________\n\n    def test_total():\n>       assert total([1, 2]) == 4\nE       assert 3 == 4\nE        +  where 3 = total([1, 2])\n\ntests/test_cart.py:9: AssertionError\n=========================== short test summary info ============================\nFAILED tests/test_cart.py::test_total - assert 3 == 4\n========================= 1 failed, 1 passed in 0.03s ==========================\n";
    let report = p.run("pytest", out, None);
    assert_eq!(places(&report.new_errors), [("tests/test_cart.py", 9)]);
    assert_eq!(report.new_errors[0].message, "test_cart.py::test_total: assert 3 == 4");

    let out = "Traceback (most recent call last):\n  File \"main.py\", line 4, in <module>\n    total(None)\n  File \"app/cart.py\", line 2, in total\n    return sum(items)\n           ^^^^^^^^^^\n  File \"/usr/lib/python3/site-packages/x.py\", line 9, in sum\nTypeError: 'NoneType' object is not iterable\n";
    let report = p.run("python main.py", out, Some(false));
    assert!(!report.is_check);
    assert_eq!(places(&report.new_errors), [("app/cart.py", 2)]);

    let ruff = "F401 [*] `os` imported but unused\n --> main.py:1:8\n  |\n1 | import os\n\nFound 1 error.\n";
    assert_eq!(places(&p.run("ruff check .", ruff, None).new_errors), [("main.py", 1)]);
    let mypy = "app/cart.py:3: error: Incompatible return value type  [return-value]\nFound 1 error in 1 file (checked 2 source files)\n";
    assert_eq!(places(&p.run("mypy .", mypy, None).new_errors), [("app/cart.py", 3)]);
}

#[test]
fn reads_jest_and_vitest() {
    let p = project(&["src/sum.test.ts"]);
    let block = "  ● sum › adds numbers\n\n    expect(received).toBe(expected) // Object.is equality\n\n    Expected: 4\n    Received: 3\n\n      3 | test('adds', () => {\n    > 4 |   expect(sum(1, 2)).toBe(4);\n        |                     ^\n\n      at Object.toBe (src/sum.test.ts:4:21)\n\n";
    let out = format!("FAIL src/sum.test.ts\n  sum\n    ✕ adds numbers (3 ms)\n\n{block}Summary of all failing tests\nFAIL src/sum.test.ts\n{block}Test Suites: 1 failed, 1 total\nTests:       1 failed, 2 passed, 3 total\n");
    let report = p.run("npx jest", &out, None);
    assert_eq!(places(&report.new_errors), [("src/sum.test.ts", 4)], "{:?}", report.new_errors);
    assert!(report.new_errors[0].message.contains("Expected: 4 Received: 3"));

    let out = " ❯ src/sum.test.ts (2 tests | 1 failed) 5ms\n\n⎯⎯⎯⎯⎯⎯⎯ Failed Tests 1 ⎯⎯⎯⎯⎯⎯⎯\n\n FAIL  src/sum.test.ts > sum > adds numbers\nAssertionError: expected 3 to be 4 // Object.is equality\n\n- Expected\n+ Received\n\n- 4\n+ 3\n\n ❯ src/sum.test.ts:6:21\n      4|\n\n Test Files  1 failed (1)\n      Tests  1 failed | 1 passed (2)\n";
    let report = p.run("npx vitest run", out, None);
    assert_eq!(report.ok, Some(false));
    assert_eq!(places(&report.new_errors), [("src/sum.test.ts", 6)], "{:?}", report.new_errors);
}

#[test]
fn reads_go_and_generic_compilers() {
    let p = project(&["store/a_test.go", "main.go", "x.c"]);
    p.store.upsert_file(&store::FileRow { path: "store/a_test.go".into(), ..Default::default() }).unwrap();
    let out = "--- FAIL: TestSave (0.00s)\n    --- FAIL: TestSave/empty (0.00s)\n        a_test.go:21: got 1, want 2\nFAIL\nFAIL\texample.com/app/store\t0.004s\n";
    let report = p.run("go test ./...", out, None);
    assert_eq!(places(&report.new_errors), [("store/a_test.go", 21)]);
    assert_eq!(report.new_errors[0].message, "TestSave/empty: got 1, want 2");
    let out = "# example.com/app\n./main.go:8:2: undefined: run\n";
    assert_eq!(places(&p.run("go build ./...", out, Some(false)).new_errors), [("main.go", 8)]);
    let out = "x.c:3:5: error: use of undeclared identifier 'y'\nmake: *** [Makefile:2: x.o] Error 1\n";
    assert_eq!(places(&p.run("make", out, None).new_errors), [("x.c", 3)]);
}

#[test]
fn fingerprint_ignores_lines_numbers_and_path_style() {
    let p = project(&["web/src/a.ts"]);
    let first = p.run("cd web && npx tsc", "src/a.ts(12,5): error TS2322: Limit is 10.\n", None);
    let absolute = p.store.root.join("web/src/a.ts");
    let again = p.run("cd web && npx tsc", &format!("{}(40,1): error TS2322: Limit is 99.\n", absolute.display()), None);
    assert_eq!(first.new_errors[0].path.as_deref(), Some("web/src/a.ts"));
    assert!(again.new_errors.is_empty());
    assert_eq!((again.known_errors[0].id, again.known_errors[0].seen), (first.new_errors[0].id, 2));
}

#[test]
fn a_pass_closes_and_a_return_reopens() {
    let p = project(&["src/main.rs", "src/lib.rs"]);
    p.run("cargo build 2>&1 | tail -40", RUSTC, Some(true));
    assert_eq!(p.store.open_errors().unwrap().len(), 2, "the exit code of tail proves nothing");
    assert!(p.run("cargo test", "test result: ok. 3 passed; 0 failed", Some(true)).closed.is_empty());
    assert_eq!(p.run("cargo build", "    Finished `dev` profile target(s) in 0.1s\n", None).closed.len(), 2);
    let back = p.run("cargo build", RUSTC, Some(false));
    assert_eq!(back.known_errors.len(), 2);
    assert_eq!(back.known_errors[0].reopened, 1);
}

#[test]
fn unknown_results_stay_unknown() {
    let p = project(&[]);
    assert_eq!(p.run("cargo test", "running 5 tests\n", None).ok, None);
    assert_eq!(p.run("cargo test", "    Finished `test` profile target(s)\nrunning 5 tests\n", None).ok, None);
    assert_eq!(p.run("cargo test; echo done", "done", Some(true)).ok, None);
    assert_eq!(p.run("cargo test || true", "", Some(true)).ok, None);
    assert_eq!(p.run("cargo test | head -3", "test result: ok. 1 passed", Some(true)).ok, None);
    assert_eq!(p.run("cargo test && git push", "test result: ok. 1 passed\nrejected", Some(false)).ok, Some(true));
    assert_eq!(p.run("npx tsc --noEmit", "", None).ok, Some(true));
    assert_eq!(p.run("cargo test", "", Some(true)).ok, Some(true));
    let ignored = p.run("ls", "error: x", Some(false));
    assert!(!ignored.is_check && ignored.new_errors.is_empty());
}

#[test]
fn notes_an_attempt_that_did_not_work() {
    let p = project(&["src/main.rs", "src/lib.rs"]);
    p.edit("src/lib.rs");
    p.run("cargo build", RUSTC, Some(false));
    p.run("cargo build", RUSTC, Some(false));
    assert!(p.store.notes(None).unwrap().is_empty(), "nothing was edited in between");
    p.edit("src/main.rs");
    p.edit("README.md");
    p.run("cargo build", &RUSTC.replace(":12:", ":15:"), Some(false));
    let notes = p.store.notes(None).unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!((notes[0].kind.as_str(), notes[0].author.as_str()), ("failed_attempt", "memorie"));
    assert_eq!(notes[0].text, "After editing src/main.rs, `cargo build` still failed with: [E0308] mismatched types (and 1 more)");
    assert_eq!(notes[0].files[0].path, "src/main.rs");

    p.edit("src/lib.rs");
    let progress = "error[E0308]: mismatched types\n  --> src/main.rs:12:18\n";
    p.run("cargo build", progress, Some(false));
    assert_eq!(p.store.notes(None).unwrap().len(), 1, "one error went away, so the edit may have helped");
}

#[test]
fn saves_no_secrets() {
    let p = project(&[]);
    let report = p.run("API_KEY=abcdef123456 npm test", "Error: login failed for password=\"hunter22\"\n", Some(false));
    assert!(!report.new_errors[0].message.contains("hunter22"));
    assert!(!report.new_errors[0].command.contains("abcdef123456"));
}

#[test]
fn gate_reports_a_failing_check_once_per_turn() {
    let p = project(&["src/main.rs", "src/lib.rs"]);
    p.prompt();
    p.run("cargo build", RUSTC, Some(false));
    assert_eq!(p.gate("t0"), None, "nothing was edited");
    p.edit("src/main.rs");
    let reason = p.gate("t1").unwrap();
    assert!(reason.contains("`cargo build`, failed") && reason.contains("src/"), "{reason}");
    assert_eq!(p.gate("t1"), None);
    p.prompt();
    assert_eq!(p.gate("t2"), None, "a turn of pure conversation");
}

#[test]
fn gate_asks_only_for_checks_known_to_pass() {
    let p = project(&["src/main.rs"]);
    p.prompt();
    p.edit("src/main.rs");
    assert_eq!(p.gate("t1"), None, "no known check");
    p.run("cargo test", "test result: ok. 1 passed; 0 failed", Some(true));
    assert_eq!(p.gate("t1"), None);
    p.edit("README.md");
    assert_eq!(p.gate("t1"), None, "documents need no check");
    p.edit("src/main.rs");
    let reason = p.gate("t1").unwrap();
    assert!(reason.contains("src/main.rs changed") && reason.contains("`cargo test`"), "{reason}");
    p.prompt();
    p.edit("src/main.rs");
    p.run("cargo test", "running 1 test", None);
    assert_eq!(p.gate("t2"), None, "a check with an unknown result is not a failure");
}

#[test]
fn long_output_is_handled_quickly() {
    let p = project(&["src/main.rs"]);
    let mut out = "test parser::tests::handles_error_case ... ok\n".repeat(4_000);
    out += RUSTC;
    p.run("cargo test", RUSTC, Some(false));
    let start = Instant::now();
    record_run(&p.store, "s1", "claude", "cargo test", &out, None).unwrap();
    let recorded = start.elapsed();
    assert!(digest::condense("cargo test", &out, 3_000).is_some());
    let total = start.elapsed();
    println!("{} chars: recorded in {recorded:?}, condensed in {:?}", out.len(), total - recorded);
    assert!(total < Duration::from_secs(2));
}

#[test]
fn reads_node_crashes_and_unittest() {
    let p = project(&["b.js"]);
    let file = p.store.root.join("b.js");
    let out = format!("{0}:1\nconst x=null; x.foo();\n                ^\n\nTypeError: Cannot read properties of null (reading 'foo')\n    at Object.<anonymous> ({0}:1:17)\n    at Module._compile (node:internal/modules/cjs/loader:1705:14)\n", file.display());
    let report = p.run("node b.js", &out, None);
    assert_eq!(report.ok, Some(false));
    assert_eq!(places(&report.new_errors), [("b.js", 1)]);
    let passed = "..\n----------------------------------------------------------------------\nRan 2 tests in 0.000s\n\nOK\n";
    assert_eq!(p.run("python -m unittest", passed, None).ok, Some(true));
}

#[test]
fn saved_commands_can_be_run_again() {
    let p = project(&[]);
    p.run("cd web && pytest -k 'cart and total' 2>&1 | tail -5", "1 passed in 0.1s", None);
    p.run("pytest -k \"it's; ok\"", "", Some(true));
    let mut query = p.store.conn.prepare("SELECT command FROM runs ORDER BY id").unwrap();
    let commands: Vec<String> = query.query_map([], |row| row.get(0)).unwrap().map(Result::unwrap).collect();
    assert_eq!(commands, ["cd web && pytest -k 'cart and total'", "pytest -k 'it'\\''s; ok'"]);
}

const NO_SRC: &str = "Traceback (most recent call last):\n  File \"main.py\", line 1, in <module>\n    import src\nModuleNotFoundError: No module named 'src'\n";
const CRASH: &str = "Traceback (most recent call last):\n  File \"main.py\", line 4, in <module>\n    run()\nValueError: bad input\n";

#[test]
fn one_off_commands_and_command_mistakes_leave_no_error() {
    let p = project(&["src/a.py", "main.py"]);
    for cmd in [
        "python3 -I -c 'import src.a'",
        "python3 -Ic 'import src.a'",
        "python3 -I -m src.a",
        "python3 - <<'EOF'\nimport src.a\nEOF",
        "node -e 'require(\"./a.js\")'",
        "node --eval='a.b()'",
        "ruby -ne 'a.b'",
        "php -r 'a.b();'",
    ] {
        assert!(p.run(cmd, CRASH, Some(false)).new_errors.is_empty(), "{cmd}");
    }
    let typed = NO_SRC.replace("main.py", "<string>");
    let mixed = p.run("pytest -q && python3 -I -c 'import src'", &format!("1 passed in 0.1s\n{typed}"), Some(false));
    assert!(mixed.new_errors.is_empty(), "after a check that passed");
    assert!(p.run("python3 -I main.py", NO_SRC, Some(false)).new_errors.is_empty());
    let missing = "python3: can't open file '/app/mian.py': [Errno 2] No such file or directory\n";
    assert!(p.run("python3 mian.py", missing, Some(false)).new_errors.is_empty());
    let usage = "usage: main.py [-h] name\nmain.py: error: the following arguments are required: name\n";
    assert!(p.run("python3 main.py", usage, Some(false)).new_errors.is_empty());
    assert!(p.store.open_errors().unwrap().is_empty());

    let dependency = NO_SRC.replace("'src'", "'requests'");
    assert_eq!(p.run("python3 main.py", &dependency, Some(false)).new_errors.len(), 1, "a real missing module");
    assert_eq!(p.run("python3 main.py -c x.toml", CRASH, Some(false)).new_errors.len(), 1, "-c is the program's");
}

#[test]
fn a_pass_with_other_options_closes_the_same_target_only() {
    let p = project(&["main.py", "web/main.py"]);
    let fails = |cmd: &str| assert_eq!(p.run(cmd, CRASH, Some(false)).ok, Some(false));
    let closes = |cmd: &str| p.run(cmd, "", Some(true)).closed.len();
    fails("python3 -I main.py --fast");
    assert_eq!(closes("python3 other.py"), 0);
    assert_eq!(closes("cd web && python3 main.py"), 0);
    assert_eq!(closes("python3 main.py export"), 0);
    assert_eq!(closes(&format!("cd {} && python main.py", p.store.root.display())), 1);

    fails("python3 -m pytest -q --tb=short");
    assert_eq!(closes("pytest -k cart"), 0, "a narrower check proves less");
    assert_eq!(closes("pytest tests/a.py"), 0);
    assert_eq!(closes("pytest -v"), 1);
}

#[test]
fn a_program_this_computer_lacks_is_not_an_error_of_the_project() {
    let project = project(&["src/app.py"]);
    for (cmd, out) in [
        ("timeout 60 cargo test", "(eval):1: command not found: timeout"),
        ("cargo test", "zsh: command not found: cargo"),
        ("cargo test", "bash: line 1: cargo: command not found"),
        ("npm test", "> app@1.0.0 test\n> jest\n\nsh: jest: command not found\nnpm error code 127\nnpm error path /app"),
        ("npm test", "> jest\n\nsh: 1: jest: not found\nnpm ERR! code ELIFECYCLE"),
        ("make test", "make: pytest: No such file or directory\nmake: *** [test] Error 1"),
        ("make test", "/bin/sh: pytest: command not found\nmake: *** [test] Error 127"),
        ("cargo fmt --check", "error: 'cargo-fmt' is not installed for the toolchain 'stable-aarch64-apple-darwin'.\nhelp: run `rustup component add rustfmt` to install it"),
        ("cargo +nightly test", "error: toolchain 'nightly-aarch64-apple-darwin' is not installed"),
        ("cargo nextest run", "error: no such command: `nextest`"),
    ] {
        let report = project.run(cmd, &format!("Exit code 127\n{out}"), Some(false));
        assert!(report.new_errors.is_empty() && report.known_errors.is_empty(), "{out}: {report:?}");
    }
    assert!(project.store.errors(None).unwrap().is_empty());
}

#[test]
fn what_the_project_itself_lacks_is_still_an_error() {
    let project = project(&["src/app.py", "src/lib.rs"]);
    for (cmd, out) in [
        ("pytest", "Traceback (most recent call last):\n  File \"src/app.py\", line 1, in <module>\n    import missing\nModuleNotFoundError: No module named 'missing'"),
        ("cargo test", "error[E0432]: unresolved import `gone`\n --> src/lib.rs:1:5"),
        ("cargo build", "error: couldn't read `src/data.txt`: No such file or directory (os error 2)"),
        ("make test", "make: *** No rule to make target 'test'.  Stop."),
        ("timeout 9 npm test; npm test", "zsh: command not found: timeout\nerror: the port is taken"),
    ] {
        let report = project.run(cmd, &format!("Exit code 1\n{out}"), Some(false));
        assert_eq!(report.new_errors.len(), 1, "{out}: {report:?}");
    }
    assert_eq!(project.store.open_errors().unwrap().len(), 5);
}
