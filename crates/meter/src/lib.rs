//! Measures what agents really spend, from their own local transcripts, and
//! replays those sessions to estimate what a change would save.

mod causes;
mod cuts;
mod earlier;
mod plan;
mod read;
mod report;
mod savings;
mod sim;
mod totals;

use std::path::{Path, PathBuf};

use anyhow::{Context, bail, ensure};

pub use causes::{Cause, Waits};
pub use read::folder_name;
pub use savings::{MIN_RUNS, Measured, Parts, Savings, Side, Tokens, Totals, known, line, measured, savings};

const HELP: &str = "memorie usage [--days N] [--project DIR] [--simulate | --savings] [--json]
Reads the local Claude Code transcripts and counts the calls of the last N days (default 7).
--project DIR  only the sessions of that folder
--simulate     replay them under each way of saving, or under yours:
    --window W   compact with this window, for all or by type: main=260000,agents=200000,claude=150000
    --start S    begin with this many tokens, the same way: agents=19000
    --back C     characters given to a chat after each compaction
    --again N    calls repeated after each compaction
    --by-start   by how large the chats start instead of by type
--savings      tokens spent and saved since Memorie was installed, over every transcript still on disk
--json         numbers for a program";

/// Sessions needed before their start is called usual.
const MIN_SESSIONS: usize = 5;

/// Median context of the first call of main sessions changed in the last `days`
/// days. `None` under 5 sessions. `base` is the Claude folder that holds
/// `projects`. Subagents, sessions under 2 calls and temporary projects are left
/// out. Quick: it only reads the beginning of each transcript.
pub fn usual_start(base: &Path, days: u64) -> Option<u64> {
    let since = read::days_ago(days);
    let folders = std::fs::read_dir(base.join("projects")).ok()?.flatten();
    let mut starts: Vec<f64> = folders
        .filter(|folder| !read::is_temporary(&folder.file_name().to_string_lossy()))
        .filter_map(|folder| std::fs::read_dir(folder.path()).ok())
        .flat_map(|files| files.flatten())
        .filter(|file| file.path().extension().is_some_and(|end| end == "jsonl"))
        .filter(|file| file.metadata().and_then(|about| about.modified()).is_ok_and(|time| time >= since))
        .filter_map(|file| read::start_after(&file.path(), 2))
        .collect();
    (starts.len() >= MIN_SESSIONS).then(|| totals::median(&mut starts) as u64)
}

struct Options {
    days: Option<u64>,
    project: Option<PathBuf>,
    simulate: bool,
    plan: plan::Plan,
    savings: bool,
    json: bool,
}

/// `memorie usage`. Only reads transcripts; the output has numbers, never text.
pub fn command(args: &[String]) -> anyhow::Result<String> {
    let base = match std::env::var_os("CLAUDE_CONFIG_DIR") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => std::env::home_dir().context("no home folder found; set HOME")?.join(".claude"),
    };
    run(&base, store::data_dir().ok().as_deref(), args)
}

fn run(base: &Path, data: Option<&Path>, args: &[String]) -> anyhow::Result<String> {
    let mut options = Options { days: None, project: None, simulate: false, plan: plan::Plan::default(), savings: false, json: false };
    let mut planned = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--days" => {
                let days = args.next().context("--days needs a number")?;
                options.days = days
                    .parse()
                    .ok()
                    .filter(|days| *days > 0)
                    .with_context(|| format!("--days needs a whole number, not '{days}'"))
                    .map(Some)?;
            }
            "--project" => {
                options.project = Some(args.next().context("--project needs a folder")?.into());
            }
            "--simulate" => options.simulate = true,
            "--savings" => options.savings = true,
            "--json" => options.json = true,
            "--help" | "-h" => return Ok(HELP.to_string()),
            "--window" | "--start" | "--back" | "--again" | "--by-start" => {
                let value = if arg == "--by-start" { None } else { args.next() };
                options.plan.take(arg, value)?;
                planned = true;
            }
            other => bail!("unknown option '{other}'\n{HELP}"),
        }
    }
    ensure!(!planned || options.simulate, "--window, --start, --back and --again go with --simulate");
    ensure!(!planned || !options.plan.is_empty(), "say what to try: --window, --start or both");
    if options.savings {
        ensure!(
            options.days.is_none() && !options.simulate,
            "--savings covers every transcript still on disk; use it without --days or --simulate"
        );
        let found = savings::measure(base, data).of(options.project.as_deref());
        return Ok(if options.json {
            serde_json::to_string_pretty(&found)?
        } else {
            savings::text(&found)?
        });
    }
    let days = options.days.unwrap_or(7);
    let since = read::days_ago(days);
    let files = read::transcripts(&base.join("projects"), since, options.project.as_deref());
    let loaded = read::load(&files, since);
    if loaded.sessions.is_empty() {
        return Ok(if options.json {
            serde_json::json!({ "days": days, "sessions": 0 }).to_string()
        } else {
            format!("No sessions with model calls in the last {days} days.")
        });
    }
    if planned {
        plan::text(&loaded, days, &options.plan, options.json)
    } else if options.simulate {
        report::simulation(&loaded, days, options.json)
    } else {
        report::usage(&loaded, days, options.json)
    }
}

#[cfg(test)]
mod tests;
