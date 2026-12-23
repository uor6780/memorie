//! One isolated question to the user's own Claude CLI: no tools, settings, hooks, MCP or history.

use crate::text::shorten;
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::{
    env,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const MAX_OUTPUT: u64 = 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Claude {
    pub exe: PathBuf,
    pub model: String,
    pub max_budget_usd: f64,
    pub timeout: Duration,
}

impl Default for Claude {
    fn default() -> Self {
        Self {
            exe: find_claude(),
            model: "haiku".into(),
            max_budget_usd: 0.10,
            timeout: Duration::from_secs(90),
        }
    }
}

#[derive(Deserialize)]
struct Output {
    #[serde(default)]
    is_error: bool,
    result: Option<String>,
    total_cost_usd: Option<f64>,
}

pub(crate) struct Answer {
    pub text: String,
    pub cost_usd: Option<f64>,
}

impl Claude {
    /// Runs in `dir`, which must hold nothing of the project.
    pub(crate) fn ask(&self, dir: &Path, system: &str, prompt: &str) -> Result<Answer> {
        if env::var_os("MEMORIE_KEEPER").is_some() {
            bail!("the Keeper cannot start itself from one of its own runs");
        }
        let mut child = Command::new(&self.exe)
            .args(["-p", "--safe-mode", "--no-session-persistence"])
            .args(["--strict-mcp-config", "--disable-slash-commands"])
            .args(["--tools", "", "--setting-sources", ""])
            .args(["--settings", r#"{"disableAllHooks":true}"#])
            .args(["--output-format", "json", "--model", &self.model])
            .args(["--max-budget-usd", &self.max_budget_usd.to_string()])
            .args(["--system-prompt", system])
            .current_dir(dir)
            .env_remove("CLAUDECODE")
            .env("MEMORIE_KEEPER", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("cannot start the Claude CLI; check that 'claude' is installed")?;

        let mut stdin = child.stdin.take().context("no input pipe")?;
        let prompt = prompt.to_owned();
        // A process that quits early closes the pipe; its exit status tells the story.
        thread::spawn(move || {
            let _ = stdin.write_all(prompt.as_bytes());
        });
        let stdout = collect(child.stdout.take().context("no output pipe")?);
        let stderr = collect(child.stderr.take().context("no error pipe")?);

        let deadline = Instant::now() + self.timeout;
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                bail!(
                    "Claude took longer than {} seconds and was stopped",
                    self.timeout.as_secs()
                );
            }
            thread::sleep(Duration::from_millis(20));
        };
        // Bounded, because a grandchild may still hold the pipe open.
        let output = stdout.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
        let errors = stderr
            .recv_timeout(Duration::from_millis(200))
            .unwrap_or_default();

        let parsed = serde_json::from_str::<Output>(output.trim()).ok();
        if let Some(Output {
            is_error: false,
            result: Some(text),
            total_cost_usd: cost_usd,
        }) = parsed
        {
            if status.success() {
                return Ok(Answer { text, cost_usd });
            }
        } else if let Some(Output {
            result: Some(reason),
            ..
        }) = parsed
        {
            bail!("Claude could not answer: {}", brief(&reason));
        }
        bail!("Claude could not answer ({status}): {}", brief(&errors))
    }
}

fn brief(text: &str) -> String {
    shorten(&digest::redact(text), 300)
}

fn collect(pipe: impl Read + Send + 'static) -> mpsc::Receiver<String> {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.take(MAX_OUTPUT).read_to_end(&mut bytes);
        let _ = send.send(String::from_utf8_lossy(&bytes).into_owned());
    });
    receive
}

/// Desktop apps do not get the PATH of the user's shell, so the usual folders are tried too.
fn find_claude() -> PathBuf {
    let name = if cfg!(windows) { "claude.exe" } else { "claude" };
    let path = env::var_os("PATH").unwrap_or_default();
    let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(|home| PathBuf::from(home).join(".local/bin"));
    env::split_paths(&path)
        .chain(home)
        .chain(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from))
        // A relative entry could pick a program out of the project.
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|file| file.is_file())
        .unwrap_or_else(|| name.into())
}
