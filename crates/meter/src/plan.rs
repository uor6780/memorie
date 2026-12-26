//! `memorie usage --simulate` with a plan of one's own: when each type of chat compacts, how large it starts,
//! what it gets back afterwards and how many calls it repeats. In tokens and by price.

use std::collections::BTreeMap;
use std::fmt::Write;

use anyhow::{Context, ensure};
use serde_json::json;

use crate::read::{Loaded, Session};
use crate::report::short;
use crate::sim::{Assumed, Lever, replay};
use crate::totals::{OUTPUT, READ, READ_LOW, WRITE, WRITE_1H, Totals, after_compaction, chars_per_token, median};

/// Claude Code compacts this far below the window it is given.
pub const RESERVE: f64 = 33_000.0;
/// The type of a conversation of the user, and the word for all the others.
pub const MAIN: &str = "main";
const AGENTS: &str = "agents";
/// Left after a compaction besides the start, when there are not enough to measure.
const LEFT: f64 = 25_000.0;
/// What a repeated call adds to the chat and writes.
const CALL_ADDS: f64 = 2_000.0;
const CALL_WRITES: f64 = 300.0;

/// What to change. By type of chat: `main`, `agents` for every subagent, or the name of one; empty for all.
#[derive(Debug, Default)]
pub struct Plan {
    windows: Vec<(String, f64)>,
    starts: Vec<(String, f64)>,
    /// Characters given to a chat after each compaction.
    pub back: f64,
    /// Calls repeated after each compaction, with their size.
    pub again: f64,
    /// Rows by how large the chats start instead of by their type.
    pub by_start: bool,
}

/// `200000`, or `main=260000,claude=200000`.
fn sizes(option: &str, text: &str) -> anyhow::Result<Vec<(String, f64)>> {
    text.split(',')
        .map(|part| {
            let (name, size) = part.rsplit_once('=').unwrap_or(("", part));
            let size: f64 = size.trim().parse::<u64>().ok().filter(|size| *size > 0).map(|size| size as f64)
                .with_context(|| format!("{option} needs tokens, such as 200000 or main=260000,agents=200000, not '{part}'"))?;
            Ok((name.trim().to_owned(), size))
        })
        .collect()
}

/// The closest one said: the type itself, then all subagents, then everything.
fn pick(said: &[(String, f64)], kind: &str) -> Option<f64> {
    let of = |name: &str| said.iter().rev().find(|(known, _)| known == name).map(|(_, size)| *size);
    of(kind).or_else(|| of(AGENTS).filter(|_| kind != MAIN)).or_else(|| of(""))
}

/// Conversations pay an hour of cache and subagents five minutes, so they are apart.
fn by_start(session: &Session) -> String {
    let start = session.calls.first().map_or(0.0, crate::read::Call::context);
    let size = [30, 45, 60, 85, 120].into_iter().find(|most| start <= f64::from(*most) * 1000.0);
    let who = if session.subagent { AGENTS } else { MAIN };
    size.map_or(format!("{who}, start over 120k"), |most| format!("{who}, start to {most:>3}k"))
}

impl Plan {
    pub fn take(&mut self, option: &str, value: Option<&String>) -> anyhow::Result<()> {
        let value = || value.with_context(|| format!("{option} needs a value"));
        let whole = |text: &String| {
            text.parse::<u32>().map(f64::from).with_context(|| format!("{option} needs a whole number, not '{text}'"))
        };
        match option {
            "--window" => {
                let new = sizes(option, value()?)?;
                ensure!(new.iter().all(|(_, size)| *size >= 100_000.0), "Claude Code accepts windows of 100000 tokens or more");
                self.windows.extend(new);
            }
            "--start" => self.starts.extend(sizes(option, value()?)?),
            "--back" => self.back = whole(value()?)?,
            "--by-start" => self.by_start = true,
            _ => self.again = whole(value()?)?,
        }
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.windows.is_empty() && self.starts.is_empty()
    }
}

#[derive(Debug, Default)]
pub struct Row {
    pub chats: usize,
    pub window: Option<f64>,
    pub start: Option<f64>,
    /// Median context after a compaction, besides the start and what is given back.
    pub left: f64,
    /// Compactions Claude Code really made by itself.
    pub compacted: usize,
    pub now: Totals,
    pub then: Totals,
}

impl Row {
    fn add(&mut self, now: &Totals, then: &Totals) {
        for (sum, more) in [(&mut self.now, now), (&mut self.then, then)] {
            sum.calls += more.calls;
            sum.input += more.input;
            sum.cache_write += more.cache_write;
            sum.cache_write_1h += more.cache_write_1h;
            sum.cache_read += more.cache_read;
            sum.cache_read_cost += more.cache_read_cost;
            sum.output += more.output;
            sum.compactions += more.compactions;
        }
    }
}

fn sent(total: &Totals) -> f64 {
    total.input + total.cache_write + total.cache_read + total.output
}

fn change(now: f64, then: f64) -> f64 {
    if now > 0.0 { (then / now - 1.0) * 100.0 } else { 0.0 }
}

/// By type of chat, the most expensive first.
pub fn rows(sessions: &[Session], plan: &Plan) -> Vec<(String, Row)> {
    let ratio = chars_per_token(sessions);
    let mut summaries: Vec<f64> = sessions.iter().flat_map(|s| &s.summaries).map(|size| *size as f64 / ratio).collect();
    let summary = if summaries.len() >= 5 { median(&mut summaries) } else { 5_000.0 };
    // What stays differs a lot between a conversation and a subagent.
    let left = |subagent: bool| after_compaction(sessions.iter().filter(|s| s.subagent == subagent), ratio).unwrap_or(LEFT);
    let left = [left(false), left(true)];
    let mut rows = BTreeMap::<String, Row>::new();
    for session in sessions {
        let kind = if session.subagent { session.agent.as_str() } else { MAIN };
        let left = left[usize::from(session.subagent)];
        let (window, start) = (pick(&plan.windows, kind), pick(&plan.starts, kind));
        let lever = Lever {
            ceiling: window.map(|size| size - RESERVE),
            agent_prefix: start,
            main_prefix: start,
            built_in: true,
            rework_calls: plan.again,
            ..Lever::default()
        };
        let assumed = Assumed {
            summary,
            handoff: 0.0,
            chars_per_token: ratio,
            built_in: left + plan.back / ratio,
            rework_added: CALL_ADDS,
            rework_output: CALL_WRITES,
        };
        let one = std::slice::from_ref(session);
        let name = if plan.by_start { by_start(session) } else { kind.to_owned() };
        let row = rows.entry(name).or_insert_with(|| Row { window, start, left, ..Row::default() });
        row.chats += 1;
        // Making a summary reads the whole chat, and no transcript has that call. With a window the replay adds its own.
        let own = own_compactions(session, summary);
        let (mut now, mut then) = (replay(one, &Lever::default(), &assumed), replay(one, &lever, &assumed));
        for total in std::iter::once(&mut now).chain(window.is_none().then_some(&mut then)) {
            total.read(own.cache_read, &session.calls[0]);
            total.output += own.output;
        }
        row.compacted += own.compactions;
        row.add(&now, &then);
    }
    let mut rows: Vec<_> = rows.into_iter().collect();
    rows.sort_by(|(_, a), (_, b)| sent(&b.now).total_cmp(&sent(&a.now)));
    rows
}

fn own_compactions(session: &Session, summary: f64) -> Totals {
    let mut own = Totals::default();
    for pair in session.calls.windows(2).filter(|pair| pair[1].auto.is_some() && !pair[1].skipped) {
        own.compactions += 1;
        own.cache_read += pair[0].context();
        own.output += summary;
    }
    own
}

pub fn text(loaded: &Loaded, days: u64, plan: &Plan, as_json: bool) -> anyhow::Result<String> {
    let rows = rows(&loaded.sessions, plan);
    let mut all = Row::default();
    for (_, row) in &rows {
        all.chats += row.chats;
        all.compacted += row.compacted;
        all.add(&row.now, &row.then);
    }
    let assumptions = [
        format!("Price: input x1, output x{OUTPUT}, cache writes x{WRITE} for 5 minutes and x{WRITE_1H} for an hour, cache reads x{READ_LOW} on Opus and Sonnet 5.5 and 5.6 and x{READ} on others, as each call reports."),
        format!("Compaction comes {} below the window. Each one costs a call that reads the whole chat, then the start and what is left are written to the cache again. None that would free under 50k. Those Claude Code made by itself cost the same, and with a window they do not come.", short(RESERVE)),
        format!("After each one, {:.0} characters are given back and {:.0} calls repeated, each adding 2k tokens.", plan.back, plan.again),
        "What is left after one comes from your real ones, by conversations and subagents (25k with fewer than 5).".to_owned(),
        "A smaller start only shrinks instructions, tools and skills, not the first prompt.".to_owned(),
        "The rest of the work is taken to be the same. This says nothing about the quality of the answers.".to_owned(),
    ];
    if as_json {
        let one = |name: &str, row: &Row| json!({
            "chat": name,
            "chats": row.chats,
            "calls": row.now.calls,
            "window": row.window,
            "start": row.start,
            "left_after_compaction": row.left.round(),
            "tokens": sent(&row.now).round(),
            "tokens_then": sent(&row.then).round(),
            "tokens_percent": change(sent(&row.now), sent(&row.then)),
            "price": row.now.cost().round(),
            "price_then": row.then.cost().round(),
            "price_percent": change(row.now.cost(), row.then.cost()),
            "compactions": row.compacted,
            "compactions_then": if row.window.is_some() { row.then.compactions } else { row.compacted },
        });
        return Ok(serde_json::to_string_pretty(&json!({
            "days": days,
            "total": one("all", &all),
            "chats": rows.iter().map(|(name, row)| one(name, row)).collect::<Vec<_>>(),
            "back_characters": plan.back,
            "repeated_calls": plan.again,
            "assumptions": assumptions,
        }))?);
    }
    let mut out = String::new();
    writeln!(out, "Your chats of the last {days} days, replayed with this plan. Tokens as sent; price in tokens of plain input.")?;
    writeln!(
        out,
        "{:<24} {:>5} {:>6} {:>7} {:>6} {:>8} {:>8} {:>6} {:>8} {:>8} {:>6} {:>9} {:>5}",
        "chat", "chats", "calls", "window", "start", "tokens", "then", "", "price", "then", "", "compacted", "then"
    )?;
    let size = |size: Option<f64>| size.map_or("-".to_owned(), short);
    for (name, row) in rows.iter().map(|(name, row)| (name.as_str(), row)).chain([("all", &all)]) {
        writeln!(
            out,
            "{:<24} {:>5} {:>6.0} {:>7} {:>6} {:>8} {:>8} {:>+5.0}% {:>8} {:>8} {:>+5.0}% {:>9} {:>5}",
            name.chars().take(24).collect::<String>(),
            row.chats,
            row.now.calls,
            size(row.window),
            size(row.start),
            short(sent(&row.now)),
            short(sent(&row.then)),
            change(sent(&row.now), sent(&row.then)),
            short(row.now.cost()),
            short(row.then.cost()),
            change(row.now.cost(), row.then.cost()),
            row.compacted,
            if row.window.is_some() || name == "all" { row.then.compactions } else { row.compacted }
        )?;
    }
    write!(out, "Assumptions:")?;
    for line in assumptions {
        write!(out, "\n- {line}")?;
    }
    Ok(out)
}
