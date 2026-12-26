//! Token totals and the split of a growing context into its sources.

use serde::Serialize;

use crate::read::{Call, Session};

/// Price weights against plain input. How a plan's limit counts cache reads is
/// not published, so every cost is shown with reads at their price and whole.
/// Reading the cache, on models without a lower price.
pub const READ: f64 = 0.1;
/// The same on Opus and Sonnet 5.5 and 5.6.
pub const READ_LOW: f64 = 0.05;
pub const READ_WHOLE: f64 = 1.0;
pub const WRITE: f64 = 1.25;
pub const WRITE_1H: f64 = 2.0;
pub const OUTPUT: f64 = 5.0;

#[derive(Debug, Default, Clone, Serialize)]
pub struct Totals {
    pub calls: f64,
    pub input: f64,
    /// All writes, those that last an hour included.
    pub cache_write: f64,
    pub cache_write_1h: f64,
    pub cache_read: f64,
    /// The same at the price of the model of each call.
    pub cache_read_cost: f64,
    pub output: f64,
    pub compactions: usize,
}

impl Totals {
    /// Cost in tokens of plain input, with cache reads at their price.
    pub fn cost(&self) -> f64 {
        self.input + self.write_cost() + self.cache_read_cost + self.output * OUTPUT
    }

    /// The same if the plan counts each token read from cache as a whole one.
    pub fn cost_reads_whole(&self) -> f64 {
        self.input + self.write_cost() + self.cache_read * READ_WHOLE + self.output * OUTPUT
    }

    pub fn write_cost(&self) -> f64 {
        (self.cache_write - self.cache_write_1h) * WRITE + self.cache_write_1h * WRITE_1H
    }

    /// Adds tokens written to the cache, `hour` of them (0 to 1) for an hour.
    pub fn write(&mut self, tokens: f64, hour: f64) {
        self.cache_write += tokens;
        self.cache_write_1h += tokens * hour;
    }

    /// Adds tokens read from the cache, as `call` pays for them.
    pub fn read(&mut self, tokens: f64, call: &Call) {
        self.cache_read += tokens;
        self.cache_read_cost += tokens * call.read_price();
    }

    pub fn context_per_call(&self) -> f64 {
        (self.input + self.cache_write + self.cache_read) / self.calls.max(1.0)
    }
}

/// The usage exactly as the provider reported it, one entry per message.
pub fn reported<'a>(sessions: impl IntoIterator<Item = &'a Session>) -> Totals {
    let mut total = Totals::default();
    for call in sessions.into_iter().flat_map(Session::counted) {
        total.calls += 1.0;
        total.input += call.input;
        total.write(call.cache_write, call.hour_share());
        total.read(call.cache_read, call);
        total.output += call.output;
    }
    total
}

/// Where the tokens added between two calls came from.
#[derive(Debug, Default)]
pub struct Added {
    pub results: Vec<(String, f64)>,
    pub inputs: f64,
    pub text: f64,
    pub other: f64,
}

/// Splits a measured growth by the characters seen in the transcript. If the
/// estimate is larger than the growth it is scaled down to it; what nobody
/// explains is `other` (prompts, reminders, hooks, kept thinking).
pub fn allocate(call: &Call, previous: &Call, growth: f64, chars_per_token: f64) -> Added {
    let tokens = |chars: usize| chars as f64 / chars_per_token;
    let mut added = Added {
        results: call.results.iter().map(|(name, size)| (name.clone(), tokens(*size))).collect(),
        inputs: tokens(previous.tools.iter().map(|(_, size)| size).sum()),
        text: tokens(previous.text_chars),
        other: 0.0,
    };
    let known = added.results.iter().map(|(_, t)| t).sum::<f64>() + added.inputs + added.text;
    if known > growth {
        let scale = if known > 0.0 { growth.max(0.0) / known } else { 0.0 };
        added.results.iter_mut().for_each(|(_, t)| *t *= scale);
        added.inputs *= scale;
        added.text *= scale;
    } else {
        added.other = growth - known;
    }
    added
}

/// The first context without the first prompt: instructions, tools and skills.
pub fn fixed_prefix(first: &Call, chars_per_token: f64) -> f64 {
    (first.context() - first.user_chars as f64 / chars_per_token).max(0.0)
}

/// Characters per token, measured where a large result alone explains the growth.
pub fn chars_per_token(sessions: &[Session]) -> f64 {
    let mut seen = Vec::new();
    for pair in sessions.iter().flat_map(|s| s.calls.windows(2)) {
        let chars: usize = pair[1].results.iter().map(|(_, size)| size).sum();
        let growth = pair[1].context() - pair[0].context() - pair[0].output;
        if chars > 8_000 && growth > 1_000.0 && !pair[1].compacted && !pair[1].attached {
            seen.push(chars as f64 / growth);
        }
    }
    if seen.len() < 20 {
        return 4.0;
    }
    median(&mut seen).clamp(2.0, 5.0)
}

/// Calls after a pause of up to `within` seconds, and what the lost cache cost.
#[derive(Debug, Default, Clone, Serialize)]
pub struct Pause {
    pub within: Option<f64>,
    pub calls: usize,
    /// Calls that read less than a quarter of the earlier context from cache.
    pub misses: usize,
    pub rewritten: f64,
    /// Weighted cost above reading those same tokens from cache.
    pub extra_cost: f64,
}

/// Cache misses by the time since the previous call. Compactions are left out.
pub fn pauses(sessions: &[Session]) -> Vec<Pause> {
    let mut all: Vec<Pause> = [Some(300.0), Some(3_600.0), Some(28_800.0), None]
        .map(|within| Pause { within, ..Pause::default() })
        .into();
    for pair in sessions.iter().flat_map(|s| s.calls.windows(2)) {
        let (before, call) = (&pair[0], &pair[1]);
        let known = before.ended > 0.0 && call.began > 0.0;
        if call.skipped || !known || crate::sim::starts_over(call, before.context()) {
            continue;
        }
        let gap = call.began - before.ended;
        let Some(pause) = all.iter_mut().find(|p| p.within.is_none_or(|limit| gap <= limit)) else {
            continue;
        };
        pause.calls += 1;
        if call.cache_read < before.context() * 0.25 {
            let lost = before.context() - call.cache_read;
            pause.misses += 1;
            pause.rewritten += lost;
            pause.extra_cost += lost * (WRITE + (WRITE_1H - WRITE) * call.hour_share() - call.read_price());
        }
    }
    all
}

/// Usage of one kind of session, and its typical size.
#[derive(Debug, Serialize)]
pub struct Kind {
    pub name: &'static str,
    pub sessions: usize,
    pub total: Totals,
    pub weighted_cost: f64,
    pub weighted_cost_reads_whole: f64,
    pub first_call_context_median: f64,
    pub calls_median: f64,
}

/// Main sessions and subagents apart.
pub fn kinds(sessions: &[Session]) -> [Kind; 2] {
    [("main sessions", false), ("subagents", true)].map(|(name, subagent)| {
        let mine = || sessions.iter().filter(|s| s.subagent == subagent);
        let total = reported(mine());
        Kind {
            name,
            sessions: mine().count(),
            weighted_cost: total.cost(),
            weighted_cost_reads_whole: total.cost_reads_whole(),
            total,
            first_call_context_median: median(
                &mut mine()
                    .map(|s| &s.calls[0])
                    .filter(|first| !first.skipped)
                    .map(Call::context)
                    .collect::<Vec<_>>(),
            ),
            calls_median: median(&mut mine().map(|s| s.counted().count() as f64).collect::<Vec<_>>()),
        }
    })
}

/// Median context after a real compaction without the fixed prefix, if there are enough.
pub fn after_compaction<'a>(sessions: impl IntoIterator<Item = &'a Session>, chars_per_token: f64) -> Option<f64> {
    let mut sizes: Vec<f64> = sessions
        .into_iter()
        .flat_map(|s| {
            let fixed = fixed_prefix(&s.calls[0], chars_per_token);
            s.calls
                .iter()
                .skip(1)
                .filter(|call| call.compacted && !call.skipped)
                .map(move |call| (call.context() - fixed).max(0.0))
        })
        .collect();
    (sizes.len() >= 5).then(|| median(&mut sizes))
}

pub fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    match values.len() {
        0 => 0.0,
        n if n % 2 == 1 => values[n / 2],
        n => (values[n / 2 - 1] + values[n / 2]) / 2.0,
    }
}
