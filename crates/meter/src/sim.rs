//! Replays real sessions with one thing changed and recounts the tokens.

use crate::read::{Call, Session};
use crate::totals::{Totals, allocate, fixed_prefix};

/// What a replay changes. The default changes nothing.
#[derive(Debug, Clone)]
pub struct Lever {
    pub name: String,
    /// Compact before a call whose context would pass this many tokens.
    pub ceiling: Option<f64>,
    /// The same, only for main sessions.
    pub main_ceiling: Option<f64>,
    /// The same, only for subagents.
    pub agent_ceiling: Option<f64>,
    /// Restart at the size real compactions leave, not at the smallest one.
    pub built_in: bool,
    /// Part of each tool's result that stays, by tool name.
    pub keep: Vec<(&'static str, f64)>,
    /// The same for subagents.
    pub keep_agents: Vec<(&'static str, f64)>,
    /// How many read-only calls in a row become one.
    pub merge: usize,
    /// Part of the fixed prefix that stays.
    pub prefix: f64,
    /// Fixed prefix of subagents in tokens, when smaller than the real one.
    pub agent_prefix: Option<f64>,
    /// Fixed prefix of main sessions in tokens, when smaller than the real one.
    pub main_prefix: Option<f64>,
    /// Part of the calls of subagents that is saved by asking for more at once.
    pub agent_batch: f64,
    /// Part of the output of subagents that stays.
    pub agent_output: f64,
    /// Calls spent finding things again after each added compaction.
    pub rework_calls: f64,
}

impl Default for Lever {
    fn default() -> Self {
        Lever {
            name: "baseline".into(),
            ceiling: None,
            main_ceiling: None,
            agent_ceiling: None,
            built_in: false,
            keep: Vec::new(),
            keep_agents: Vec::new(),
            merge: 1,
            prefix: 1.0,
            agent_prefix: None,
            main_prefix: None,
            agent_batch: 0.0,
            agent_output: 1.0,
            rework_calls: 0.0,
        }
    }
}

/// Sizes that a replay has to assume, in tokens.
#[derive(Debug, Clone, Copy)]
pub struct Assumed {
    pub summary: f64,
    pub handoff: f64,
    pub chars_per_token: f64,
    /// Context a real compaction leaves, without the fixed prefix.
    pub built_in: f64,
    /// Tokens each rework call adds, and its output.
    pub rework_added: f64,
    pub rework_output: f64,
}

/// A compaction that would free less than this is not worth its own cost.
pub const MIN_GAIN: f64 = 50_000.0;

/// Whether this call starts from a compacted or cleared context.
pub fn starts_over(call: &Call, before: f64) -> bool {
    call.compacted || call.context() < before * 0.6
}

pub fn replay(sessions: &[Session], lever: &Lever, assumed: &Assumed) -> Totals {
    let mut total = Totals::default();
    let mut owed = 0.0;
    for session in sessions {
        one(session, lever, assumed, &mut owed, &mut total);
    }
    total
}

/// `owed` is the part of a call that batching still has to save; it goes on
/// from one session to the next, so short sessions count too.
fn one(session: &Session, lever: &Lever, assumed: &Assumed, owed: &mut f64, total: &mut Totals) {
    let Some(first) = session.calls.first() else {
        return;
    };
    let fixed = fixed_prefix(first, assumed.chars_per_token);
    // Real and replayed context as it stood after the previous call.
    let agent = session.subagent;
    let keep = if agent { &lever.keep_agents } else { &lever.keep };
    let size = if agent { lever.agent_prefix } else { lever.main_prefix };
    let ceiling = if agent { lever.agent_ceiling } else { lever.main_ceiling }.or(lever.ceiling);
    let batch = if agent { lever.agent_batch } else { 0.0 };
    let talk = if agent { lever.agent_output } else { 1.0 };
    // Added compactions write to the cache as this session does.
    let written: f64 = session.calls.iter().map(|c| c.cache_write).sum();
    let hour = session.calls.iter().map(|c| c.cache_write_1h).sum::<f64>() / written.max(1.0);
    let (mut real, mut real_body) = (0.0_f64, 0.0_f64);
    let (mut sent, mut body) = (0.0_f64, 0.0_f64);
    // Carried from merged calls into the next one that is really sent.
    let mut hit_held = 1.0_f64;
    let mut run = 0;
    let mut was_reading = false;

    for (at, call) in session.calls.iter().enumerate() {
        let context = call.context();
        let prefix_real = fixed.min(context);
        let mut prefix = prefix_real * lever.prefix;
        if let Some(size) = size {
            prefix = prefix.min(size);
        }
        let body_now = context - prefix_real;
        let over = at > 0 && starts_over(call, real);
        // With an earlier window, Claude Code's own compaction would not have come here: the chat goes on.
        let moved = over && ceiling.is_some() && call.auto.is_some();
        let restart = over && !moved;

        // How much of the earlier context the provider really had in its cache.
        let hit = if real > 0.0 && !moved { (call.cache_read / real).min(1.0) } else { 1.0 };
        let beyond = (call.cache_read - real).max(0.0);
        let growth = context - real;
        let mut added = 0.0;
        if at == 0 {
            added = body_now;
        } else if restart && body_now < real_body {
            body = body_now.min(body);
        } else if body_now >= real_body {
            added = kept(&session.calls[at - 1], call, body_now - real_body, keep, assumed);
        } else if real_body > 0.0 && !moved {
            body *= body_now / real_body;
        }
        real = context;
        real_body = body_now;

        // A read-only call right after another one: both could have been one.
        run = if was_reading && call.read_only && !restart { run + 1 } else { 0 };
        was_reading = call.read_only;
        let mut merged = lever.merge > 1 && run % lever.merge != 0;
        if !call.skipped {
            *owed += batch;
        }
        // The first call and the final answer are always needed.
        if !merged && !call.skipped && *owed >= 1.0 && at > 0 && !restart && at + 1 < session.calls.len() {
            merged = true;
            *owed -= 1.0;
        }
        if merged {
            body += added;
            hit_held = hit_held.min(hit);
            if !call.skipped {
                // Its request still has to be written, now by the earlier call.
                total.output += call.output * talk;
            }
            continue;
        }
        let hit = hit.min(std::mem::replace(&mut hit_held, 1.0));

        let mut small = assumed.summary + assumed.handoff;
        if lever.built_in {
            small = small.max(assumed.built_in);
        }
        if let Some(limit) = ceiling
            && at > 0
            && !restart
            && prefix + body + added > limit
            && body > small + MIN_GAIN
        {
            let before = sent;
            body = small + added;
            sent = prefix + body;
            if !call.skipped {
                total.compactions += 1;
                total.calls += 2.0;
                // The compaction call reads everything and writes the summary.
                total.read(before * hit, call);
                total.write(before * (1.0 - hit), hour);
                total.output += assumed.summary + call.output * talk;
                // The next call writes the new context whole, prefix included.
                total.write(sent, hour);
                total.calls += lever.rework_calls;
                total.read(lever.rework_calls * sent, call);
                total.write(lever.rework_calls * assumed.rework_added, hour);
                total.output += lever.rework_calls * assumed.rework_output;
            }
            let again = lever.rework_calls * assumed.rework_added;
            body += again;
            sent += again;
            continue;
        }

        body += added;
        let before = sent;
        sent = prefix + body;
        if call.skipped {
            continue;
        }
        let read = if restart {
            // The provider's own share for this call, on the new size.
            sent * call.cache_read / context
        } else {
            let share = if growth > 0.0 { ((sent - before) / growth).clamp(0.0, 1.0) } else { 1.0 };
            (before * hit + beyond * share).min(sent)
        };
        let fresh = sent - read;
        let paid = call.input + call.cache_write;
        let plain = if paid > 0.0 { call.input / paid } else { 0.0 };
        total.calls += 1.0;
        total.read(read, call);
        total.input += fresh * plain;
        total.write(fresh * (1.0 - plain), call.hour_share());
        total.output += call.output * talk;
    }
}

/// What is left of the tokens a call added once its tool results are shortened.
fn kept(prev: &Call, call: &Call, growth: f64, keep: &[(&str, f64)], assumed: &Assumed) -> f64 {
    let saved: f64 = allocate(call, prev, growth, assumed.chars_per_token)
        .results
        .iter()
        .map(|(name, tokens)| {
            let keep = keep.iter().find(|(tool, _)| tool == name);
            tokens * (1.0 - keep.map_or(1.0, |(_, part)| *part))
        })
        .sum();
    growth - saved
}
