//! Drives the real binary with the JSON that Claude Code and Codex send.

use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

struct World {
    _dir: tempfile::TempDir,
    home: PathBuf,
    project: PathBuf,
}

const GUIDE: &str = "# Authentication\n\nPeople sign in with a passkey. The server sends a challenge \
that expires after five minutes.\nA session is an HttpOnly cookie, and refresh tokens rotate on every \
use.\nSessions are stored in the sessions table and removed when the person signs out.\n";

const FAILURE: &str = "Exit code 101\n\nrunning 1 test\ntest cart::tests::total_rounds ... FAILED\n\n\
failures:\n\n---- cart::tests::total_rounds stdout ----\nthread 'cart::tests::total_rounds' (77) \
panicked at src/cart.rs:9:5:\nassertion `left == right` failed: cart total is wrong\n  left: 1050\n \
right: 1049\n\nfailures:\n    cart::tests::total_rounds\n\ntest result: FAILED. 0 passed; 1 failed; 0 \
ignored; 0 measured; 0 filtered out\n";

const PASS: &str = "running 1 test\ntest cart::tests::total_rounds ... ok\n\ntest result: ok. 1 passed; \
0 failed; 0 ignored; 0 measured; 0 filtered out\n";

impl World {
    fn new(folder: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (home, project) = (dir.path().join("home"), dir.path().join(folder));
        for folder in [".git", "src", "docs"] {
            fs::create_dir_all(project.join(folder)).unwrap();
        }
        fs::write(project.join("Cargo.toml"), "[package]\nname = \"shop\"\n").unwrap();
        fs::write(
            project.join("src/cart.rs"),
            "/// Adds up the cart total, with discounts.\npub fn cart_total(prices: &[f64]) -> i64 {\n    \
             prices.iter().sum::<f64>().round() as i64\n}\n",
        )
        .unwrap();
        fs::write(project.join("src/mail.rs"), "pub fn send_mail(to: &str) {}\n").unwrap();
        fs::write(project.join("docs/authentication.md"), GUIDE).unwrap();
        Self { _dir: dir, home, project }
    }

    fn run(&self, args: &[&str], input: &[u8]) -> String {
        let mut child = Command::new(env!("CARGO_BIN_EXE_memorie"))
            .args(args)
            .current_dir(&self.project)
            .env("MEMORIE_HOME", &self.home)
            .env_remove("CLAUDE_PROJECT_DIR")
            .env_remove("MEMORIE_KEEPER")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(input);
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    /// Every answer of a hook must be one JSON object.
    fn hook(&self, agent: &str, session: &str, event: &str, fields: Value) -> Value {
        let mut input = json!({
            "session_id": session,
            "cwd": self.project,
            "transcript_path": "/dev/null",
            "hook_event_name": event,
        });
        input.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        let answer: Value =
            serde_json::from_str(&self.run(&["hook", agent], input.to_string().as_bytes())).unwrap();
        assert!(answer.is_object());
        answer
    }

    fn export(&self) -> Value {
        serde_json::from_str(&self.run(&["export"], b"")).unwrap()
    }

    fn edit(&self, session: &str, from: &str, to: &str) {
        let path = self.project.join("src/cart.rs");
        let fields = json!({
            "tool_name": "Edit",
            "tool_input": {"file_path": path, "old_string": from, "new_string": to},
            "tool_response": {"filePath": path},
        });
        self.hook("claude", session, "PreToolUse", fields.clone());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(from));
        fs::write(&path, text.replace(from, to)).unwrap();
        self.hook("claude", session, "PostToolUse", fields);
    }

    fn fail(&self, session: &str) -> Value {
        self.hook(
            "claude",
            session,
            "PostToolUseFailure",
            json!({"tool_name": "Bash", "tool_input": {"command": "cargo test"}, "error": FAILURE}),
        )
    }

    fn pass(&self, session: &str) -> Value {
        self.hook(
            "claude",
            session,
            "PostToolUse",
            json!({
                "tool_name": "Bash",
                "tool_input": {"command": "cargo test"},
                "tool_response": {"stdout": PASS, "stderr": "", "interrupted": false, "isImage": false},
            }),
        )
    }
}

fn context(answer: &Value) -> &str {
    answer["hookSpecificOutput"]["additionalContext"].as_str().unwrap_or_default()
}

fn errors(world: &World) -> String {
    world.run(&["errors"], b"")
}

#[test]
fn work_moves_from_claude_to_codex() {
    let world = World::new("mi tienda ñandú");
    world.run(&["open"], b"");
    world.hook("claude", "c1", "SessionStart", json!({"source": "startup"}));
    let packet = world.hook(
        "claude",
        "c1",
        "UserPromptSubmit",
        json!({"prompt": "The cart total is rounded wrong, fix it", "prompt_id": "p1"}),
    );
    let told = context(&packet);
    assert!(told.contains("`memorie page --no`") && !told.contains("src/"), "nothing was decided yet, and files are not guessed: {told}");

    world.edit("c1", ".round() as i64", ".ceil() as i64");
    world.fail("c1");
    world.edit("c1", ".ceil() as i64", ".trunc() as i64");
    let again = world.fail("c1");
    assert!(context(&again).contains("cart total is wrong"), "{again}");
    world.run(
        &["note", "Money is kept in integer cents", "--kind", "decision", "--why",
          "floats lose cents in the cart total", "--file", "src/cart.rs"],
        b"",
    );
    let notes = world.run(&["notes"], b"");
    assert!(notes.contains("failed_attempt"), "{notes}");
    assert!(world.run(&["show", "note:1"], b"").contains("Change tried: - .ceil()"));
    assert!(world.run(&["show", "error:1"], b"").contains("Status: open"));

    let brief = world.hook("codex", "x1", "SessionStart", json!({"source": "startup"}));
    let packet = world.hook(
        "codex",
        "x1",
        "UserPromptSubmit",
        json!({"prompt": "arregla el total del carrito en src/cart.rs", "turn_id": "t1"}),
    );
    let patch = "*** Begin Patch\n*** Update File: src/cart.rs\n@@\n-a\n+b\n*** End Patch";
    let before = world.hook("codex", "x1", "PreToolUse", json!({"tool_name": "apply_patch", "tool_input": {"command": patch}}));
    let given = format!("{}\n{}\n{}", context(&brief), context(&packet), context(&before));
    for expected in ["integer cents", "cart total is wrong", "src/cart.rs", ".ceil() as i64 / + .trunc()"] {
        assert!(given.contains(expected), "missing {expected}:\n{given}");
    }
    assert!(given.to_lowercase().contains("tried") || given.contains("ailed attempt"), "{given}");
    let repeat = world.hook(
        "codex",
        "x1",
        "UserPromptSubmit",
        json!({"prompt": "arregla el total del carrito en src/cart.rs", "turn_id": "t2"}),
    );
    assert!(!context(&repeat).contains("integer cents"), "sent twice: {repeat}");
}

#[test]
fn an_error_closes_when_the_check_passes_and_reopens_when_it_returns() {
    let world = World::new("shop");
    world.run(&["open"], b"");
    world.fail("c1");
    assert!(errors(&world).contains("cart total is wrong"));
    world.pass("c1");
    assert!(!errors(&world).contains("cart total is wrong"));
    let back = world.fail("c2");
    assert!(context(&back).contains("came back after a fix"), "{back}");
    assert!(errors(&world).contains("cart total is wrong"));
}

#[test]
fn a_duplicate_document_is_named_once_and_never_refused() {
    let world = World::new("shop");
    world.run(&["open"], b"");
    for (agent, session, tool, input) in [
        (
            "claude",
            "c1",
            "Write",
            json!({"file_path": world.project.join("docs/auth-guide.md"), "content": GUIDE}),
        ),
        (
            "codex",
            "x1",
            "apply_patch",
            json!({"command": format!(
                "*** Begin Patch\n*** Add File: docs/auth-guide.md\n{}*** End Patch\n",
                GUIDE.lines().map(|line| format!("+{line}\n")).collect::<String>(),
            )}),
        ),
    ] {
        let fields = json!({"tool_name": tool, "tool_input": input});
        let first = world.hook(agent, session, "PreToolUse", fields.clone());
        assert!(first["hookSpecificOutput"]["permissionDecision"].is_null(), "{first}");
        assert!(context(&first).contains("docs/authentication.md"), "{first}");
        let second = world.hook(agent, session, "PreToolUse", fields);
        assert!(!context(&second).contains("docs/authentication.md"), "{second}");
    }
}

#[test]
fn the_end_of_a_turn_is_never_given_back() {
    let world = World::new("shop");
    world.run(&["open"], b"");
    let prompt = |id: &str| {
        world.hook("claude", "c1", "UserPromptSubmit", json!({"prompt": "go on", "prompt_id": id}))
    };
    let stop = |id: &str| {
        world.hook(
            "claude",
            "c1",
            "Stop",
            json!({"prompt_id": id, "last_assistant_message": "Done.", "stop_hook_active": false}),
        )
    };
    prompt("p1");
    assert_eq!(stop("p1"), json!({}), "nothing was edited");
    prompt("p2");
    world.edit("c1", ".round()", ".ceil()");
    world.fail("c1");
    assert_eq!(stop("p2"), json!({}));
    prompt("p3");
    world.edit("c1", ".ceil()", ".floor()");
    world.pass("c1");
    assert_eq!(stop("p3"), json!({}), "the check passed");
}

#[test]
fn compacting_a_chat_allows_everything_to_be_sent_again() {
    let world = World::new("shop");
    world.run(&["open"], b"");
    // The notes are saved while the chat is open: a chat that starts later hears them at its start.
    world.hook("claude", "c1", "SessionStart", json!({"source": "startup"}));
    world.run(&["note", "The cart total is rounded once, at the end", "--kind", "decision"], b"");
    world.run(&["note", "Parcels leave the depot sealed", "--kind", "decision"], b"");
    let ask = || {
        let fields = json!({"prompt": "change how the cart total is rounded", "prompt_id": "p"});
        let answer = world.hook("claude", "c1", "UserPromptSubmit", fields);
        assert!(!context(&answer).contains("Parcels") && !context(&answer).contains("Likely"), "{answer}");
        context(&answer).contains("once, at the end")
    };
    assert!(ask());
    assert!(!ask());
    world.hook("claude", "c1", "SessionStart", json!({"source": "compact"}));
    assert!(!ask(), "once per chat, compacted or not");
    let later = world.hook("claude", "c2", "SessionStart", json!({"source": "startup"}));
    assert!(context(&later).contains("once, at the end"), "{later}");
    let asked = world.hook("claude", "c2", "UserPromptSubmit", json!({"prompt": "change how the cart total is rounded", "prompt_id": "q"}));
    assert!(!context(&asked).contains("once, at the end"), "never twice: {asked}");
}

#[test]
fn huge_outputs_are_shortened_and_kept() {
    let world = World::new("shop");
    let mut output = String::from("running 20000 tests\n");
    for number in 0..20_000 {
        output += &format!("test orders::tests::case_{number}_is_priced_as_expected ... ok\n");
    }
    output += "\ntest result: ok. 20000 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n";
    assert!(output.len() > 1_000_000);
    let run = |agent: &str, output: Value| {
        let fields = json!({
            "tool_name": "Bash",
            "tool_input": {"command": "cargo test"},
            "tool_response": output,
        });
        world.hook(agent, "s1", "PostToolUse", fields)
    };
    let response = json!({"stdout": output, "stderr": "", "interrupted": false, "isImage": false});
    let answer = run("claude", response);
    let replaced = &answer["hookSpecificOutput"]["updatedToolOutput"];
    let short = replaced["stdout"].as_str().unwrap();
    assert!(short.len() < 4_000, "{}", short.len());
    assert!(short.contains("20000 passed"));
    assert_eq!(replaced["interrupted"], false);
    let id = short.split("memorie show ").nth(1).unwrap().trim_end_matches(']');
    let original = world.run(&["show", id], b"");
    assert!(original.contains("case_0_is") && original.contains("case_19999_is"));

    assert_eq!(run("codex", output.into()), json!({}), "a success must not look like a failure");
}

#[test]
fn a_long_failure_is_shortened_for_codex_without_losing_it() {
    let world = World::new("shop");
    let passing: String =
        (0..300).map(|n| format!("test orders::tests::case_{n}_is_priced ... ok\n")).collect();
    let output = FAILURE.replace("running 1 test\n", &format!("running 301 tests\n{passing}"));
    let answer = world.hook(
        "codex",
        "x1",
        "PostToolUse",
        json!({
            "tool_name": "Bash",
            "tool_input": {"command": "cargo test"},
            "tool_response": output,
            "turn_id": "t1",
        }),
    );
    assert_eq!(answer["decision"], "block");
    let reason = answer["reason"].as_str().unwrap();
    assert!(reason.contains("cart total is wrong") && reason.contains("src/cart.rs:9"), "{reason}");
    assert!(reason.len() < output.len() / 4);
    assert!(errors(&world).contains("cart total is wrong"));
}

#[test]
fn secrets_never_reach_the_disk() {
    let world = World::new("shop");
    let secret = format!("ghp_{}", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8");
    world.run(&["open"], b"");
    world.hook("claude", "c1", "UserPromptSubmit", json!({"prompt": format!("use {secret} to log in")}));
    world.hook(
        "claude",
        "c1",
        "PostToolUseFailure",
        json!({
            "tool_name": "Bash",
            "tool_input": {"command": format!("GH={secret} cargo test")},
            "error": format!("{FAILURE}\nerror: bad login {secret}\n"),
        }),
    );
    let path = world.project.join("src/login.rs");
    fs::write(&path, format!("const KEY: &str = \"{secret}\";\n")).unwrap();
    let input = json!({"file_path": path, "content": format!("const KEY: &str = \"{secret}\";\n")});
    world.hook("claude", "c1", "PostToolUse", json!({"tool_name": "Write", "tool_input": input, "tool_response": {}}));
    world.hook("claude", "c1", "Stop", json!({"last_assistant_message": format!("Logged in with {secret}")}));
    world.run(&["note", &format!("Log in with {secret}")], b"");

    // Everything Memorie keeps, with the copies that the tidying makes and the chats that are no project yet.
    let mut folders = vec![world.home.clone()];
    let mut read = 0;
    while let Some(folder) = folders.pop() {
        for file in fs::read_dir(folder).into_iter().flatten() {
            let path = file.unwrap().path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            // The tidying that the last hook started may close the database, and SQLite then takes its side files away.
            let bytes = match fs::read(&path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                found => found.unwrap(),
            };
            read += 1;
            let found = bytes.windows(secret.len()).any(|part| part == secret.as_bytes());
            assert!(!found, "{} has the secret", path.display());
        }
    }
    assert!(read > 1);
}

#[test]
fn strange_input_never_stops_an_agent() {
    let world = World::new("shop");
    for input in [
        &b""[..],
        b"{",
        b"null",
        b"[]",
        b"\xff\xfe{}",
        b"{\"hook_event_name\":\"Stop\"}",
        b"{\"session_id\":5,\"cwd\":[]}",
        b"{\"session_id\":\"s\",\"cwd\":\"/no/such/folder\",\"hook_event_name\":\"Stop\"}",
    ] {
        for agent in ["claude", "codex"] {
            let answer = world.run(&["hook", agent], input);
            assert!(serde_json::from_str::<Value>(&answer).unwrap().is_object());
        }
    }
    for event in
        ["SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "PostToolUseFailure", "Stop", "New"]
    {
        for fields in [
            json!({}),
            json!({"prompt": 5, "tool_name": "Bash", "tool_input": null, "tool_response": []}),
            json!({"tool_name": "Write", "tool_input": {"file_path": "../../x"}, "tool_response": null}),
            json!({"tool_name": "apply_patch", "tool_input": "*** Add File: \n+a\n"}),
        ] {
            world.hook("claude", "s1", event, fields.clone());
            world.hook("codex", "s2", event, fields);
        }
    }
}

#[test]
fn a_broken_memory_never_stops_an_agent() {
    let world = World::new("shop");
    world.run(&["open"], b"");
    let folder = fs::read_dir(world.home.join("projects")).unwrap().next().unwrap().unwrap().path();
    let start = || world.hook("claude", "s1", "SessionStart", json!({"source": "startup"}));
    for name in ["memory.db", "memory.db-wal", "memory.db-shm"] {
        let _ = fs::remove_file(folder.join(name));
    }
    start();
    assert!(folder.join("memory.db").exists());
    for name in ["memory.db-wal", "memory.db-shm"] {
        let _ = fs::remove_file(folder.join(name));
    }
    fs::write(folder.join("memory.db"), "this is not a database, and it is long enough to be read").unwrap();
    let told = start();
    assert!(told == json!({}) || context(&told).starts_with("Memorie is at work here"), "{told}");
}

#[test]
fn parallel_hooks_all_answer_and_lose_nothing() {
    let world = World::new("shop");
    thread::scope(|scope| {
        for worker in 0..8 {
            let world = &world;
            scope.spawn(move || {
                let agent = if worker % 2 == 0 { "claude" } else { "codex" };
                for turn in 0..5 {
                    let prompt = format!("question {turn} from worker {worker}");
                    let session = format!("s{worker}");
                    world.hook(agent, &session, "SessionStart", json!({"source": "startup"}));
                    world.hook(agent, &session, "UserPromptSubmit", json!({"prompt": prompt}));
                    world.fail(&session);
                }
            });
        }
    });
    let database = fs::read_dir(world.home.join("projects")).unwrap().next().unwrap().unwrap().path();
    let store = store::Store::open_at(&database.join("memory.db"), &world.project).unwrap();
    let count = |sql: &str| store.conn.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap();
    assert_eq!(count("SELECT COUNT(*) FROM events WHERE kind = 'prompt'"), 40);
    assert_eq!(count("SELECT seen FROM errors"), 40);
    assert!(!world.export().is_null());
}

/// Run with: cargo test --release -p cli --test story -- --ignored --nocapture
#[test]
#[ignore = "measures time"]
fn hook_times() {
    let world = World::new("shop");
    for number in 0..1_000 {
        let body: String = (0..40)
            .map(|line| format!("pub fn order_{number}_step_{line}(price: i64) -> i64 {{ price + {line} }}\n"))
            .collect();
        fs::write(world.project.join(format!("src/order_{number}.rs")), body).unwrap();
    }
    world.run(&["open"], b"");
    let path = world.project.join("src/cart.rs");
    let edit = json!({
        "tool_name": "Edit",
        "tool_input": {"file_path": path, "old_string": "a", "new_string": "b"},
        "tool_response": {},
    });
    let long = "test orders::tests::is_priced ... ok\n".repeat(5_000);
    let bash = |output: &str| {
        json!({
            "tool_name": "Bash",
            "tool_input": {"command": "cargo test"},
            "tool_response": {"stdout": output, "stderr": "", "interrupted": false, "isImage": false},
        })
    };
    let failure = json!({"tool_name": "Bash", "tool_input": {"command": "cargo test"}, "error": FAILURE});
    let cases = [
        ("SessionStart", "SessionStart", json!({"source": "startup"})),
        ("UserPromptSubmit", "UserPromptSubmit", json!({"prompt": "fix the order price in the cart total"})),
        ("PreToolUse edit", "PreToolUse", edit.clone()),
        ("PreToolUse new document", "PreToolUse", json!({
            "tool_name": "Write",
            "tool_input": {"file_path": world.project.join("docs/new.md"), "content": GUIDE},
        })),
        ("PostToolUse edit", "PostToolUse", edit),
        ("PostToolUse short output", "PostToolUse", bash(PASS)),
        ("PostToolUse 185 kB output", "PostToolUse", bash(&long)),
        ("PostToolUseFailure", "PostToolUseFailure", failure),
        ("Stop", "Stop", json!({"last_assistant_message": "Done.", "prompt_id": "p"})),
    ];
    for (name, event, fields) in cases {
        let mut times: Vec<Duration> = (0..100)
            .map(|turn| {
                let start = Instant::now();
                world.hook("claude", &format!("s{turn}"), event, fields.clone());
                start.elapsed()
            })
            .collect();
        times.sort();
        let ms = |index: usize| times[index].as_secs_f64() * 1e3;
        println!("{name:28} p50 {:5.1} ms  p95 {:5.1} ms  max {:5.1} ms", ms(49), ms(94), ms(99));
    }
}

#[test]
fn another_version_of_a_file_is_answered_with_the_original() {
    let world = World::new("shop");
    fs::write(world.project.join("cart.js"), "let a = 1;\n").unwrap();
    world.run(&["open"], b"");
    let write = |name: &str| {
        let input = json!({"file_path": world.project.join(name), "content": "let b = 2;\n"});
        world.hook("claude", "c1", "PreToolUse", json!({"tool_name": "Write", "tool_input": input}))
    };
    let told = write("cart-new.js");
    assert!(context(&told).contains("\"cart.js\" already exists") && context(&told).contains("edit that file in place"), "{told}");
    assert!(told["hookSpecificOutput"]["permissionDecision"].is_null(), "{told}");
    assert!(!context(&write("cart-new.js")).contains("already exists"));
    assert!(!context(&write("checkout.js")).contains("already exists"));
}
