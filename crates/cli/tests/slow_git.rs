//! A new chat in a project where Git takes its time.
#![cfg(unix)]

use serde_json::{Value, json};
use std::{
    env, fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

struct World {
    _dir: tempfile::TempDir,
    home: PathBuf,
}

impl World {
    /// `git status` waits `seconds` before it answers. Everything else is the real Git.
    fn new(seconds: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        fs::create_dir_all(home.join("shop")).unwrap();
        fs::create_dir_all(home.join("bin")).unwrap();
        let real = env::split_paths(&env::var_os("PATH").unwrap()).map(|folder| folder.join("git")).find(|path| path.is_file()).unwrap();
        let slow = format!("#!/bin/sh\ncase \"$*\" in *' status '*) sleep {seconds};; esac\nexec '{}' \"$@\"\n", real.display());
        fs::write(home.join("bin/git"), slow).unwrap();
        fs::set_permissions(home.join("bin/git"), fs::Permissions::from_mode(0o755)).unwrap();
        let world = Self { _dir: dir, home };
        assert!(Command::new(real).args(["init", "-q"]).arg(world.home.join("shop")).status().unwrap().success());
        fs::write(world.home.join("shop/cart.js"), "let total = 0;\n").unwrap();
        assert!(world.command().arg("open").output().unwrap().status.success());
        world.hook("old", "UserPromptSubmit", json!({"prompt": "Prices are whole cents"}));
        world.hook("old", "Stop", json!({"last_assistant_message": "The invoice page is left."}));
        world
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_memorie"));
        let path = env::join_paths([self.home.join("bin")].into_iter().chain(env::split_paths(&env::var_os("PATH").unwrap()))).unwrap();
        command
            .current_dir(self.home.join("shop"))
            .env("PATH", path)
            .env("HOME", &self.home)
            .env("MEMORIE_HOME", self.home.join("data"))
            .env_remove("CLAUDE_PROJECT_DIR")
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("MEMORIE_KEEPER");
        command
    }

    fn hook(&self, session: &str, event: &str, fields: Value) -> String {
        let mut input = json!({"session_id": session, "cwd": self.home.join("shop"), "hook_event_name": event});
        input.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        let mut child = self.command().args(["hook", "claude"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(input.to_string().as_bytes()).unwrap();
        String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
    }
}

#[test]
fn a_git_that_does_not_answer_holds_nothing_back() {
    let world = World::new("5");
    let start = Instant::now();
    let text = world.hook("new", "SessionStart", json!({"source": "startup"}));
    assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
    assert!(text.contains("Prices are whole cents") && text.contains("The invoice page is left."), "{text}");
    assert!(text.contains("Git status: not read in time"), "{text}");
}

#[test]
fn the_start_of_a_chat_waits_a_little_for_git() {
    let world = World::new("0.06");
    // Another program may hold the computer for longer than the limit.
    let texts: Vec<String> = (0..8).map(|at| world.hook(&format!("new{at}"), "SessionStart", json!({"source": "startup"}))).collect();
    assert!(texts.iter().any(|text| text.contains("Git status, not committed: new cart.js")), "{texts:?}");
}
