//! What an earlier compaction spared, from chats that Claude Code really compacted because of a window that
//! Memorie set.
//!
//! The chat is walked again as it would have gone on without that window: the size it had, plus what it grew
//! afterwards, until the size where Claude Code compacts by itself. What each call really sent is taken off that.
//! So are the summary call, what was read again, and the calls that only read again. What Memorie itself had
//! put in the chat is on neither side: it counts as a cost apart.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::plan::RESERVE;
use crate::read::{Call, Session, only_reads};
use crate::savings::{CHARS_PER_TOKEN, Tokens, hash_text, new_price};
use crate::totals::{OUTPUT, READ_WHOLE, median};

/// Every window that the subagents of some version of Memorie have had. The present ones are in `agents/`.
const AGENT_WINDOWS: [f64; 1] = [233_000.0];
/// Claude Code's own point on models of a million tokens, by its default window of 400,000.
const USUAL: f64 = 367_000.0;
/// A chat this large was on such a model, so its own point was not near.
const LARGE: f64 = 180_000.0;
/// Compaction may begin slightly under its point, because Claude Code estimates the size.
const EARLY: f64 = 0.97;
/// Claude Code also compacts a conversation left waiting, for reasons of its own.
const WAIT: f64 = 300.0;
/// Shorter lines repeat by chance.
const LINE: usize = 30;

/// One call, as far as this needs it. Numbers only.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    /// Context without what Memorie put in it.
    size: f64,
    output: f64,
    /// Part of the earlier context that was in the cache, and part of this one.
    hit: f64,
    cached: f64,
    /// Price of a token read from the cache, and of a new one.
    read: f64,
    new: f64,
    /// Tokens that arrived with it and had been in the chat before the last compaction.
    again: f64,
    /// It only asked to read such things.
    only_again: bool,
    /// It is not counted: before the install, or it only used Memorie and counts whole as a cost.
    out: bool,
    start: Start,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
enum Start {
    #[default]
    GoesOn,
    /// Compacted by hand or after a wait, cleared or resumed.
    Over,
    /// Compacted by Claude Code, which was full at this size, with a summary of so many tokens.
    Auto { at: f64, summary: f64 },
}

/// Tokens of the chat when Claude Code compacted it for its size.
pub fn full(session: &Session, at: usize) -> Option<f64> {
    let call = &session.calls[at];
    let waited = |last: &Call| !session.subagent && last.ended > 0.0 && call.compacted_at - last.ended > WAIT;
    call.auto.filter(|_| !at.checked_sub(1).is_some_and(|last| waited(&session.calls[last])))
}

/// `own` is what Memorie had put in the context of each call, and `out` which ones do not count.
pub fn steps(session: &Session, own: &[f64], out: &[bool], transcript: &Path) -> Vec<Step> {
    // Most chats were never compacted, and reading one twice takes time.
    if !session.calls.iter().zip(out).skip(1).any(|(call, out)| call.auto.is_some() && !out) {
        return Vec::new();
    }
    let again = File::open(transcript).map(|file| read_again(BufReader::with_capacity(1 << 20, file))).unwrap_or_default();
    let mut summaries = session.summaries.iter();
    let mut before = 0.0;
    let mut asked = 0.0;
    session.calls.iter().enumerate().map(|(at, call)| {
        let start = if at == 0 || !crate::sim::starts_over(call, before) {
            Start::GoesOn
        } else if let Some(size) = full(session, at) {
            // A summary without a text is taken to be long.
            let summary = summaries.next().map_or(5_000.0, |chars| *chars as f64 / CHARS_PER_TOKEN);
            Start::Auto { at: size, summary }
        } else {
            if call.compacted {
                summaries.next();
            }
            Start::Over
        };
        let hit = (call.cache_read / before.max(1.0)).min(1.0);
        before = call.context();
        let (repeated, all) = again.get(&call.id).copied().unwrap_or_default();
        Step {
            size: (call.context() - own[at]).max(0.0),
            output: call.output,
            hit,
            cached: (call.cache_read / call.context().max(1.0)).min(1.0),
            read: call.read_price(),
            new: new_price(call),
            again: std::mem::replace(&mut asked, repeated as f64 / CHARS_PER_TOKEN),
            only_again: call.read_only && repeated * 2 > all,
            out: out[at],
            start,
        }
    }).collect()
}

/// Characters that each call asked for and had been in the chat before the last compaction, and all it asked
/// for. Only of calls that look at things: what a test prints twice was not read again.
fn read_again(mut from: impl BufRead) -> HashMap<String, (usize, usize)> {
    let (mut known, mut fresh) = (HashSet::new(), HashSet::new());
    let mut asked = HashMap::<String, (String, bool)>::new();
    let mut found = HashMap::<String, (usize, usize)>::new();
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        if !from.read_until(b'\n', &mut buffer).is_ok_and(|size| size > 0) {
            return found;
        }
        let Ok(line) = serde_json::from_slice::<Value>(&buffer) else { continue };
        if line["subtype"] == "compact_boundary" {
            known.extend(fresh.drain());
        }
        let message = &line["message"];
        for block in message["content"].as_array().into_iter().flatten() {
            match block["type"].as_str() {
                Some("tool_use") => {
                    let (name, input) = (block["name"].as_str().unwrap_or_default(), &block["input"]);
                    // What it wrote was in the chat too.
                    for text in ["content", "new_string", "command"].into_iter().filter_map(|key| input[key].as_str()) {
                        fresh.extend(marks(text).map(|(mark, _)| mark));
                    }
                    if let (Some(id), Some(call)) = (block["id"].as_str(), message["id"].as_str()) {
                        asked.insert(id.to_owned(), (call.to_owned(), only_reads(name, input)));
                    }
                }
                Some("tool_result") => {
                    let id = block["tool_use_id"].as_str().unwrap_or_default();
                    let (call, reads) = asked.get(id).cloned().unwrap_or_default();
                    let (mut again, mut all) = (0, 0);
                    let parts = block["content"].as_array().into_iter().flatten().filter_map(|part| part["text"].as_str());
                    for (mark, size) in parts.chain(block["content"].as_str()).flat_map(marks) {
                        all += size;
                        // Once read again it is in the chat again.
                        again += if reads && known.remove(&mark) { size } else { 0 };
                        fresh.insert(mark);
                    }
                    let sum = found.entry(call).or_default();
                    *sum = (sum.0 + again, sum.1 + all);
                }
                _ => {}
            }
        }
    }
}

/// The long lines of a text, without the numbers that a tool puts before them.
fn marks(text: &str) -> impl Iterator<Item = (u64, usize)> {
    text.lines().filter_map(|line| {
        let size = line.len() + 1;
        let line = line.trim_start();
        let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
        let line = rest.strip_prefix(['\t', ':', '-', '→']).filter(|_| rest.len() < line.len()).unwrap_or(line).trim();
        (line.len() > LINE).then(|| (hash_text(line), size))
    })
}

/// Which windows Memorie set, and where Claude Code would have compacted without them.
#[derive(Debug, Default, Clone)]
pub struct Windows {
    /// In the settings, for every chat.
    pub chats: Vec<f64>,
    /// The person's own, in place of the default of Claude Code.
    pub person: Option<f64>,
    /// Learned, by model: where its chats were compacted without a window of Memorie.
    pub usual: HashMap<String, f64>,
}

impl Windows {
    /// `ours` tells that the chat has the instructions of an agent of Memorie, which bring its window.
    fn caused(&self, at: f64, ours: bool) -> bool {
        let agents = AGENT_WINDOWS.iter().copied().chain(present()).filter(|_| ours);
        agents.chain(self.chats.iter().copied()).any(|window| at >= (window - RESERVE) * EARLY && at < window)
    }

    /// Learns where each model compacts by itself. For each chat: its model, whether it is an agent of Memorie, and
    /// the sizes at which it was full.
    pub fn learn<'a>(&mut self, chats: impl Iterator<Item = (&'a str, bool, &'a [f64])>) {
        let mut all = HashMap::<String, Vec<f64>>::new();
        for (model, ours, sizes) in chats {
            all.entry(model.to_owned()).or_default().extend(sizes.iter().filter(|at| !self.caused(**at, ours)));
        }
        self.usual = all.into_iter().filter(|(_, sizes)| !sizes.is_empty()).map(|(model, mut sizes)| (model, median(&mut sizes))).collect();
    }

    fn natural(&self, model: &str, at: f64) -> Option<f64> {
        let usual = self.usual.get(model).copied().or_else(|| (at > LARGE).then_some(USUAL))?;
        let person = self.person.map_or(USUAL, |window| window - RESERVE);
        Some(usual.min(USUAL).min(person)).filter(|natural| *natural > at)
    }
}

/// The windows in the agents of this version.
fn present() -> impl Iterator<Item = f64> {
    [
        include_str!("../../../agents/general-purpose.md"),
        include_str!("../../../agents/memorie-light.md"),
        include_str!("../../../agents/memorie-full.md"),
    ].into_iter().filter_map(window)
}

/// The window that the file of an agent sets.
pub fn window(agent: &str) -> Option<f64> {
    agent.lines().find_map(|line| line.strip_prefix("autoCompactWindow:"))?.trim().parse().ok()
}

/// What was spared, net of what the compactions cost.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Spared {
    pub net: Tokens,
    pub compactions: usize,
    /// Already taken off: the calls that wrote the summaries, and what was read again.
    pub summaries: Tokens,
    pub again: Tokens,
}

/// Tokens of context, `hit` of them from the cache.
fn context(tokens: f64, hit: f64, step: &Step) -> Tokens {
    let of = |read: f64| tokens * (hit * read + (1.0 - hit) * step.new);
    Tokens { sent: tokens, weighted: of(step.read), weighted_reads_whole: of(READ_WHOLE) }
}

/// The call that writes a summary: it reads the whole chat from the cache.
fn summary(size: f64, words: f64, step: &Step) -> Tokens {
    let mut all = context(size, 1.0, step);
    all.add(Tokens { sent: words, weighted: words * OUTPUT, weighted_reads_whole: words * OUTPUT });
    all
}

/// `larger` is how much more an ordinary subagent would have started with, which counts apart: with it the
/// chat would have come sooner to its own compaction.
pub fn spared(steps: &[Step], model: &str, ours: bool, larger: f64, windows: &Windows) -> Spared {
    let mut found = Spared::default();
    // The chat as it would be now, and where it would be compacted.
    let mut other: Option<(f64, f64)> = None;
    // What a compaction leaves.
    let (mut left, mut words) = (0.0, 0.0);
    let mut before = 0.0;
    for step in steps {
        let mut other_cost = None;
        match step.start {
            Start::Auto { at, summary: said } if !step.out && windows.caused(at, ours) => {
                if let Some(natural) = windows.natural(model, at + larger) {
                    // The last size that was really sent, a little less than what was compacted.
                    let size = other.map_or(before, |(size, _)| size);
                    let cost = summary(before, said, step);
                    found.net.add(cost.times(-1.0));
                    found.summaries.add(cost);
                    found.compactions += 1;
                    other = Some((size, natural - larger));
                    (left, words) = (step.size, said);
                    other_cost = Some(context(size, 1.0, step));
                } else {
                    other = None;
                }
            }
            Start::Auto { .. } | Start::Over => other = None,
            Start::GoesOn => {
                if let Some((size, natural)) = &mut other {
                    let grown = step.size - before;
                    let new = if grown > 0.0 { (grown - step.again).max(0.0) } else { grown };
                    let old = *size;
                    *size = (*size + new).max(0.0);
                    let mut cost = context(old.min(*size), step.hit, step);
                    cost.add(context((*size - old).max(0.0), 0.0, step));
                    if *size > *natural {
                        found.net.add(summary(old, words, step));
                        *size = left;
                        cost = context(left, 0.0, step);
                    }
                    other_cost = Some(cost);
                }
            }
        }
        if let Some(cost) = other_cost.filter(|_| !step.out) {
            let real = context(step.size, step.cached, step);
            if step.only_again {
                let mut whole = real;
                whole.add(Tokens { sent: step.output, weighted: step.output * OUTPUT, weighted_reads_whole: step.output * OUTPUT });
                found.net.add(whole.times(-1.0));
                found.again.add(whole);
            } else {
                found.net.add(cost);
                found.net.add(real.times(-1.0));
            }
        }
        before = step.size;
    }
    found
}
