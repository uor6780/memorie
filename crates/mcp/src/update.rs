//! Hands the conversation to the program installed now, when an update replaced the one that is running.

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{self, Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, SystemTime},
};

/// How long the new program has to answer the first message.
const START: Duration = Duration::from_secs(10);

#[derive(PartialEq, Clone, Copy)]
struct Stamp {
    size: u64,
    changed: Option<SystemTime>,
}

/// The file this process was started from, and how it was then.
pub struct Program {
    path: PathBuf,
    arguments: Vec<OsString>,
    stamp: Stamp,
}

impl Program {
    pub fn current() -> Option<Self> {
        let path = env::current_exe().ok()?;
        Some(Self { stamp: stamp(&path)?, arguments: env::args_os().skip(1).collect(), path })
    }

    /// True once for each change. A program that is gone is no change: this one keeps working.
    fn was_replaced(&mut self) -> bool {
        let Some(now) = stamp(&self.path).filter(|now| *now != self.stamp) else { return false };
        self.stamp = now;
        true
    }

    /// The new program, ready to go on where this one is. `None` when there is none or it does not start.
    pub fn successor(&mut self, hello: Option<&Value>) -> Option<Successor> {
        let hello = hello?;
        if !self.was_replaced() {
            return None;
        }
        Successor::start(&self.path, &self.arguments, hello)
            .inspect_err(|error| eprintln!("memorie: the updated program did not start, so this one goes on: {error:#}"))
            .ok()
    }
}

fn stamp(path: &PathBuf) -> Option<Stamp> {
    let found = fs::metadata(path).ok()?;
    Some(Stamp { size: found.len(), changed: found.modified().ok() })
}

pub struct Successor {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    /// Only another version may offer other tools.
    is_other: bool,
}

impl Successor {
    fn start(path: &PathBuf, arguments: &[OsString], hello: &Value) -> Result<Self> {
        let mut child = Command::new(path)
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let greeted = greet(&mut child, hello);
        if greeted.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let (input, output, is_other) = greeted?;
        Ok(Self { child, input, output, is_other })
    }

    /// Passes every message on, `first` before the rest, until either side ends.
    pub fn relay(mut self, first: &[u8], lines: &mpsc::Receiver<io::Result<Vec<u8>>>) -> Result<()> {
        let (mut output, is_other) = (self.output, self.is_other);
        let answers = thread::Builder::new().name("memorie-relay".into()).spawn(move || {
            let changed = json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" });
            let mut client = io::stdout().lock();
            // The answer the client waits for goes first: some read one line for each question.
            let mut answer = Vec::new();
            let _ = output
                .read_until(b'\n', &mut answer)
                .and_then(|_| client.write_all(&answer))
                .and_then(|()| if is_other { writeln!(client, "{changed}") } else { Ok(()) })
                .and_then(|()| client.flush())
                .and_then(|()| io::copy(&mut output, &mut client));
            // Nobody is left to answer, or to read the answers.
            process::exit(0);
        })?;
        let mut line = first.to_vec();
        loop {
            if !line.ends_with(b"\n") {
                line.push(b'\n');
            }
            if self.input.write_all(&line).and_then(|()| self.input.flush()).is_err() {
                break;
            }
            match lines.recv() {
                Ok(next) => line = next?,
                Err(_) => break,
            }
        }
        drop(self.input);
        let _ = self.child.wait();
        let _ = answers.join();
        Ok(())
    }
}

/// Repeats the client's first message to the new program, which the client does not see.
fn greet(child: &mut Child, hello: &Value) -> Result<(ChildStdin, BufReader<ChildStdout>, bool)> {
    let mut input = child.stdin.take().context("no input")?;
    let mut output = BufReader::new(child.stdout.take().context("no output")?);
    let mut hello = hello.clone();
    hello["id"] = json!("memorie-update");
    let ready = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    input.write_all(format!("{hello}\n").as_bytes())?;
    input.flush()?;
    let (sender, answer) = mpsc::channel();
    thread::spawn(move || {
        let mut line = String::new();
        let read = output.by_ref().take(1 << 20).read_line(&mut line);
        let _ = sender.send((read.map(|_| line), output));
    });
    let (line, output) = answer.recv_timeout(START).context("no answer")?;
    let answer: Value = serde_json::from_str(&line?).context("no valid answer")?;
    ensure!(answer["result"]["serverInfo"].is_object(), "not a memory server");
    input.write_all(format!("{ready}\n").as_bytes())?;
    input.flush()?;
    Ok((input, output, answer["result"]["serverInfo"]["version"] != env!("CARGO_PKG_VERSION")))
}
