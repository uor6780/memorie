//! A new chat gets everything in time also when years of work are remembered. What is too late is dropped in
//! silence, so what this looks for is the text itself.

use serde_json::{Value, json};
use std::{
    env, fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use store::{NewEvent, Store};

const CHATS: i64 = 300;
const TURNS: i64 = 30;

fn hook(home: &Path, project: &Path, part: &str, input: &Value) -> (String, Duration) {
    let start = Instant::now();
    let mut child = Command::new(env!("CARGO_BIN_EXE_memorie"))
        .args(["hook", "claude", "--part", part])
        .current_dir(project)
        .env("MEMORIE_HOME", home.join("data"))
        .env("HOME", home)
        .env_remove("CLAUDE_PROJECT_DIR")
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("MEMORIE_KEEPER")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.to_string().as_bytes()).unwrap();
    let done = child.wait_with_output().unwrap();
    let answer: Value = serde_json::from_slice(&done.stdout).unwrap();
    let text = answer["hookSpecificOutput"]["additionalContext"].as_str().unwrap_or_default().to_owned();
    (text, start.elapsed())
}

/// 54,000 events. The time of these questions depends on how many there are, more than on their size.
fn fill(store: &Store) {
    let first = store::now() - (CHATS + 10) * 1_000_000;
    let output = format!("$ cargo test\n{}", "ok line\n".repeat(280));
    store
        .atomic(|| {
            let mut chat = store.conn.prepare("INSERT INTO sessions (id, agent, started, last_seen) VALUES (?1, 'claude', ?2, ?3)")?;
            let mut result = store.conn.prepare(
                "INSERT INTO events (session, agent, ts, kind, tool, title, body) VALUES (?1, 'claude', ?2, 'tool', 'Bash', 'cargo test', ?3)",
            )?;
            for at in 0..CHATS {
                let (id, began) = (format!("s{at}"), first + at * 1_000_000);
                chat.execute((&id, began, began + 900_000))?;
                let say = |kind: &str, body: String, ts: i64| -> anyhow::Result<()> {
                    let event = NewEvent { session: id.clone(), agent: "claude".into(), kind: kind.into(), title: "t".into(), body, ..NewEvent::default() };
                    let event = store.add_event(&event)?;
                    store.conn.prepare_cached("UPDATE events SET ts = ?2 WHERE id = ?1")?.execute([event, ts])?;
                    Ok(())
                };
                for turn in 0..TURNS {
                    let ts = began + turn * 1_000;
                    say("prompt", match (at, turn) {
                        (3, 5) => "Invoices for a giraffe are never rounded, because the zoo pays by weight.".to_owned(),
                        _ => format!("Total {turn} of ledger {at} must always be rounded, because the auditor of ledger {at} asks for it."),
                    }, ts)?;
                    for _ in 0..4 {
                        result.execute((&id, ts, &output))?;
                    }
                    say("reply", format!("Ledger {at} is done up to total {turn}."), ts)?;
                }
            }
            Ok(())
        })
        .unwrap();
}

#[test]
fn a_new_chat_gets_everything_in_time_from_a_large_memory() {
    let dir = tempfile::tempdir().unwrap();
    let home = fs::canonicalize(dir.path()).unwrap();
    let project = home.join("shop");
    fs::create_dir_all(project.join("src")).unwrap();
    assert!(Command::new("git").args(["init", "-q"]).current_dir(&project).status().unwrap().success());
    fs::write(project.join("src/giraffe.rs"), "/// The invoices of a giraffe.\npub fn giraffe_invoices() -> i64 {\n    1\n}\n").unwrap();
    // SAFETY: the only test of this program, and no other thread runs yet.
    unsafe {
        env::set_var("MEMORIE_HOME", home.join("data"));
        env::set_var("HOME", &home);
    }
    let store = Store::open(&project).unwrap();
    store::registry::touch(&project).unwrap();
    fill(&store);
    drop(store);

    let prompt = "Add an export to giraffe_invoices in src/giraffe.rs";
    let ask = |chat: &str, event: &str, part: &str| {
        let input = json!({"session_id": chat, "cwd": project, "hook_event_name": event, "source": "startup", "prompt": prompt, "transcript_path": "/dev/null"});
        hook(&home, &project, part, &input)
    };
    // The best of three, because other programs run too.
    let mut best = [Duration::MAX; 3];
    let mut whole = 0;
    let mut last = String::new();
    for chat in ["new-1", "new-2", "new-3"] {
        let (start, took) = ask(chat, "SessionStart", "1");
        best[0] = best[0].min(took);
        let (files, took) = ask(chat, "UserPromptSubmit", "2");
        best[2] = best[2].min(took);
        let (recalled, took) = ask(chat, "UserPromptSubmit", "1");
        best[1] = best[1].min(took);
        let has_all = start.contains("ledger 299")
            && start.contains("WHERE THE WORK STANDS")
            && start.contains("Ledger 299 is done up to total 29")
            && (start.clone() + &recalled).contains("never rounded, because the zoo pays by weight")
            && files.contains("pub fn giraffe_invoices");
        whole += usize::from(has_all);
        // The next one starts after the same chats.
        Store::open(&project).unwrap().conn.execute("DELETE FROM events WHERE session = ?1", [chat]).unwrap();
        last = format!("START\n{start}\nPROMPT\n{recalled}\nFILES\n{files}");
    }
    println!("start {:?}, prompt {:?}, files {:?}", best[0], best[1], best[2]);
    assert!(whole >= 2, "{whole} of 3 were whole\n{last}");
    assert!(best.iter().all(|took| took.as_millis() < 600), "{best:?}");
}
