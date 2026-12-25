//! A chat of one project that runs the checks of another, through the real hooks.

use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};
use store::Store;

const FAILED: &str = "Exit code 101\nthread 'cart' panicked at tests/cart.rs:7:5:\nassertion failed: total == 0\n\
                      test cart ... FAILED\ntest result: FAILED. 0 passed; 1 failed; 0 ignored\n";

struct World {
    _dir: tempfile::TempDir,
    home: PathBuf,
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        for name in ["chat", "other", "unknown"] {
            fs::create_dir_all(home.join(name).join(".git")).unwrap();
            fs::create_dir_all(home.join(name).join("tests")).unwrap();
            fs::write(home.join(name).join("tests/cart.rs"), "x\n").unwrap();
        }
        let world = Self { _dir: dir, home };
        for name in ["chat", "other"] {
            let output = world.command().args(["open"]).arg(world.home.join(name)).output().unwrap();
            assert!(output.status.success(), "{output:?}");
        }
        world
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_memorie"));
        command
            .current_dir(self.home.join("chat"))
            .env("HOME", &self.home)
            .env("MEMORIE_HOME", self.home.join("data"))
            .env("CLAUDE_PROJECT_DIR", self.home.join("chat"))
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("MEMORIE_KEEPER");
        command
    }

    fn hook(&self, event: &str, fields: Value) -> String {
        let mut input = json!({"session_id": "s", "cwd": self.home.join("chat"), "hook_event_name": event});
        input.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        let mut child =
            self.command().args(["hook", "claude"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(input.to_string().as_bytes()).unwrap();
        String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
    }

    fn fails(&self, command: &str) -> String {
        self.hook("PostToolUseFailure", json!({"tool_name": "Bash", "tool_input": {"command": command}, "error": FAILED}))
    }

    fn passes(&self, command: &str) {
        let response = json!({"stdout": "", "stderr": "", "interrupted": false});
        self.hook("PostToolUse", json!({"tool_name": "Bash", "tool_input": {"command": command}, "tool_response": response}));
    }

    fn store(&self, name: &str) -> Store {
        let root = self.home.join(name);
        Store::open_at(&self.home.join("data/projects").join(store::project_id(&root)).join("memory.db"), &root).unwrap()
    }

    fn open(&self, name: &str) -> usize {
        self.store(name).open_errors().unwrap().len()
    }
}

#[test]
fn an_error_belongs_to_the_project_where_the_command_ran() {
    let world = World::new();
    world.fails("cd ~/other && cargo test --test cart 2>&1");
    assert_eq!((world.open("chat"), world.open("other")), (0, 1));
    let error = &world.store("other").open_errors().unwrap()[0];
    assert_eq!(error.path.as_deref(), Some("tests/cart.rs"));

    // The chat keeps what was done in it, and still hears that the error is known.
    let events = world.store("chat").recent_events(Some("s"), 10).unwrap();
    assert_eq!(events.len(), 1);
    assert!(events[0].body.contains("assertion failed"));
    assert!(world.store("other").recent_events(None, 10).unwrap().is_empty());
    assert!(world.fails("cd ~/other && cargo test --test cart").contains("Seen 2 times"));

    let full = world.home.join("other");
    world.passes(&format!("cd {} && cargo test --workspace > $O", full.display()));
    assert_eq!(world.open("other"), 0);
}

#[test]
fn a_folder_that_is_no_known_project_leaves_no_error() {
    let world = World::new();
    for command in ["cd ~/unknown && cargo test", "cd \"$(mktemp -d)\" && cargo test", "cd ../unknown && cargo test"] {
        world.fails(command);
        assert_eq!((world.open("chat"), world.open("other")), (0, 0), "{command}");
    }
    assert!(!world.home.join("data/projects").join(store::project_id(&world.home.join("unknown"))).exists());

    // Without another folder, or with one inside, everything stays as it was.
    world.fails("cd tests && cargo test");
    assert_eq!((world.open("chat"), world.open("other")), (1, 0));
    // What passes somewhere else says nothing about this one.
    world.passes("cd ~/unknown/tests && cargo test");
    world.passes("cd ~/other/tests && cargo test");
    assert_eq!(world.open("chat"), 1);
    // Two projects in one line: a failure could be of either, a pass is of both.
    world.fails("cd ~/other && cargo test && cd ~/chat/tests && cargo test");
    assert_eq!((world.open("chat"), world.open("other")), (1, 0));
    world.passes("cd ~/other && cargo test && cd ~/chat/tests && cargo test");
    assert_eq!(world.open("chat"), 0);
}

#[test]
fn a_pass_after_other_lines_counts() {
    let world = World::new();
    world.fails("cd ~/other && cargo test --test cart");
    world.passes("cd ~/other; cargo test; true");
    world.passes("cd ~/other\ntest -f done || cargo test");
    world.passes("cd ~/other; cargo test | cat");
    assert_eq!(world.open("other"), 1);
    world.passes("cd ~/other\nexport CI=1; cargo test");
    assert_eq!(world.open("other"), 0);
}
