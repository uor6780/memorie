//! Text and JSON for an agent or a person to read.

use std::collections::HashMap;
use std::fmt::Write;

use serde_json::json;

use crate::read::{Loaded, Session};
use crate::sim::{Assumed, Lever, MIN_GAIN, replay, starts_over};
use crate::totals::{
    OUTPUT, READ, READ_LOW, READ_WHOLE, Totals, WRITE, WRITE_1H, after_compaction, allocate, chars_per_token, fixed_prefix,
    kinds, median, pauses, reported,
};

/// How many sources the text report lists; the rest are added up.
const SOURCES: usize = 8;

pub fn usage(loaded: &Loaded, days: u64, as_json: bool) -> anyhow::Result<String> {
    let sessions = &loaded.sessions;
    let total = reported(sessions);
    let ratio = chars_per_token(sessions);
    let cost = total.cost().max(1.0);
    let sources = carried(sessions, ratio);
    let whole = sources.iter().map(|(_, tokens)| tokens).sum::<f64>().max(1.0);
    let first = sessions.iter().map(|s| &s.calls[0]).filter(|call| !call.skipped);
    let first = median(&mut first.map(crate::read::Call::context).collect::<Vec<_>>());
    let long = total.cache_write_1h;
    let whole_cost = total.cost_reads_whole().max(1.0);
    let share = |part: f64| part / cost * 100.0;
    let share_whole = |part: f64| part / whole_cost * 100.0;
    if as_json {
        return Ok(serde_json::to_string_pretty(&json!({
            "days": days,
            "sessions": sessions.len(),
            "unreadable_lines": loaded.bad_lines,
            "total": total,
            "context_per_call": total.context_per_call().round(),
            "first_call_context_median": first,
            "weighted_cost": total.cost().round(),
            "weighted_cost_reads_whole": total.cost_reads_whole().round(),
            "cost_percent": {
                "cache_read": share(total.cache_read_cost),
                "cache_write": share(total.write_cost()),
                "output": share(total.output * OUTPUT),
                "input": share(total.input),
            },
            "cost_percent_reads_whole": {
                "cache_read": share_whole(total.cache_read * READ_WHOLE),
                "cache_write": share_whole(total.write_cost()),
                "output": share_whole(total.output * OUTPUT),
                "input": share_whole(total.input),
            },
            "carried_estimate": sources
                .iter()
                .map(|(name, tokens)| json!({
                    "source": name,
                    "tokens": tokens.round(),
                    "percent": tokens / whole * 100.0,
                }))
                .collect::<Vec<_>>(),
            "kinds": kinds(sessions),
            "pauses": pauses(sessions),
            "chars_per_token": ratio,
        }))?);
    }
    let mut out = String::new();
    writeln!(
        out,
        "Last {days} days: {} sessions (subagents included), {} model calls.",
        sessions.len(),
        total.calls
    )?;
    writeln!(
        out,
        "Average context per call {}; first call of a session {} (median).",
        short(total.context_per_call()),
        short(first)
    )?;
    writeln!(
        out,
        "Measured, share of weighted cost. How a plan counts cache reads is not published, so there are two readings: their price (x{READ_LOW} on Opus and Sonnet 5.5 and 5.6, x{READ} on others) | whole."
    )?;
    for (name, tokens, weight, whole) in [
        ("cache read", total.cache_read, total.cache_read_cost / total.cache_read.max(1.0), READ_WHOLE),
        ("cache write, 5 min", total.cache_write - long, WRITE, WRITE),
        ("cache write, 1 hour", long, WRITE_1H, WRITE_1H),
        ("output", total.output, OUTPUT, OUTPUT),
        ("plain input", total.input, 1.0, 1.0),
    ] {
        let weights = if weight == whole { weight.to_string() } else { format!("{weight:.2} | {whole}") };
        writeln!(
            out,
            "  {:3.0}% | {:3.0}% {name}: {} x {weights}",
            share(tokens * weight),
            share_whole(tokens * whole),
            short(tokens)
        )?;
    }
    writeln!(out, "The same cost by who spent it, and the part lost to an expired cache:")?;
    for kind in kinds(sessions).iter().filter(|kind| kind.sessions > 0) {
        writeln!(
            out,
            "  {:3.0}% | {:3.0}% {}: {}, {} calls ({} each, median), first call {} (median)",
            share(kind.weighted_cost),
            share_whole(kind.weighted_cost_reads_whole),
            kind.name,
            kind.sessions,
            kind.total.calls,
            kind.calls_median,
            short(kind.first_call_context_median)
        )?;
    }
    let (soon, late): (Vec<_>, Vec<_>) =
        pauses(sessions).into_iter().partition(|p| p.within == Some(300.0));
    let extra = |of: &[crate::totals::Pause]| share(of.iter().map(|p| p.extra_cost).sum());
    writeln!(
        out,
        "  {:3.1}% extra for contexts written again after a pause over 5 minutes, {:.1}% after shorter ones",
        extra(&late),
        extra(&soon)
    )?;
    writeln!(out, "What the context is made of, counted again on every call (estimate):")?;
    for (name, tokens) in sources.iter().take(SOURCES) {
        writeln!(out, "  {:3.0}% {name}: {}", tokens / whole * 100.0, short(*tokens))?;
    }
    let rest: f64 = sources.iter().skip(SOURCES).map(|(_, tokens)| tokens).sum();
    if rest > 0.0 {
        writeln!(out, "  {:3.0}% other sources: {}", rest / whole * 100.0, short(rest))?;
    }
    write!(
        out,
        "The split uses {ratio:.1} characters per token and is fitted to the measured growth of each call."
    )?;
    if loaded.bad_lines > 0 {
        write!(out, "\n{} unreadable lines skipped.", loaded.bad_lines)?;
    }
    Ok(out)
}

/// Tokens of each source times the calls that carried them. Adds up to the
/// whole context sent.
pub fn carried(sessions: &[Session], ratio: f64) -> Vec<(String, f64)> {
    let mut all = HashMap::<String, f64>::new();
    for session in sessions {
        let fixed = fixed_prefix(&session.calls[0], ratio);
        let mut held = HashMap::<String, f64>::new();
        let mut before = 0.0;
        for (at, call) in session.calls.iter().enumerate() {
            let prefix = fixed.min(call.context());
            let body = call.context() - prefix;
            let old: f64 = held.values().sum();
            if at == 0 {
                held.insert("prompts, reminders, thinking".into(), body);
            } else if starts_over(call, before) {
                held.clear();
                held.insert("compaction summaries".into(), body);
            } else if body < old {
                let scale = body / old;
                held.values_mut().for_each(|tokens| *tokens *= scale);
            } else {
                let added = allocate(call, &session.calls[at - 1], body - old, ratio);
                for (name, tokens) in added.results {
                    *held.entry(format!("{name} results")).or_default() += tokens;
                }
                *held.entry("tool inputs".into()).or_default() += added.inputs;
                *held.entry("model text".into()).or_default() += added.text;
                *held.entry("prompts, reminders, thinking".into()).or_default() += added.other;
            }
            before = call.context();
            if !call.skipped {
                *all.entry("fixed prefix".into()).or_default() += prefix;
                for (name, tokens) in &held {
                    *all.entry(name.clone()).or_default() += tokens;
                }
            }
        }
    }
    let mut all: Vec<_> = all.into_iter().filter(|(_, tokens)| *tokens > 0.0).collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    all
}

/// Changes to subagents and to main sessions, apart and together.
fn parts() -> Vec<Lever> {
    let agents = |start: f64, batch: f64, output: f64| Lever {
        agent_prefix: (start > 0.0).then_some(start * 1000.0),
        agent_batch: batch,
        agent_output: output,
        ..Lever::default()
    };
    let main = |window: f64, start: f64| Lever {
        main_ceiling: (window > 0.0).then_some(window * 1000.0),
        main_prefix: (start > 0.0).then_some(start * 1000.0),
        built_in: true,
        ..Lever::default()
    };
    let both = |agents: &Lever, main: &Lever| Lever {
        main_ceiling: main.main_ceiling,
        main_prefix: main.main_prefix,
        built_in: true,
        ..agents.clone()
    };
    let windowed = |agents: &Lever, rework: f64| Lever {
        agent_ceiling: Some(200_000.0),
        built_in: true,
        rework_calls: rework,
        ..agents.clone()
    };
    let (low, high) = (agents(30.0, 0.2, 0.8), agents(13.0, 0.35, 0.8));
    let every_main = main(200.0, 40.0);
    [
        ("subagents start at 30k", agents(30.0, 0.0, 1.0)),
        ("subagents start at 20k", agents(20.0, 0.0, 1.0)),
        ("subagents start at 13k", agents(13.0, 0.0, 1.0)),
        ("subagents, 20% fewer calls", agents(0.0, 0.2, 1.0)),
        ("subagents, 35% fewer calls", agents(0.0, 0.35, 1.0)),
        ("subagents, output -20%", agents(0.0, 0.0, 0.8)),
        ("subagents 13k, 20% fewer calls", agents(13.0, 0.2, 1.0)),
        ("subagents 13k, 35% fewer calls", agents(13.0, 0.35, 1.0)),
        ("subagents all: 30k, 20%, -20%", low.clone()),
        ("subagents all: 13k, 35%, -20%", high.clone()),
        ("main, window 200k", main(200.0, 0.0)),
        ("main, start at 40k", main(0.0, 40.0)),
        ("main, both", every_main.clone()),
        ("everything, 30k, 20%, -20%", both(&low, &every_main)),
        ("everything, 13k, 35%, -20%", both(&high, &every_main)),
        ("subagents, window 200k", windowed(&Lever::default(), 0.0)),
        ("  and start at 13k", windowed(&agents(13.0, 0.0, 1.0), 0.0)),
        ("  and 20% fewer calls", windowed(&agents(13.0, 0.2, 1.0), 0.0)),
        ("  and main, both", both(&windowed(&agents(13.0, 0.2, 1.0), 0.0), &every_main)),
        ("  and rework", both(&windowed(&agents(13.0, 0.2, 1.0), 5.0), &every_main)),
        ("everything, 13k, and window", both(&windowed(&high, 0.0), &every_main)),
        ("  and rework", both(&windowed(&high, 5.0), &every_main)),
    ]
    .map(|(name, lever)| Lever { name: name.into(), ..lever })
    .into()
}

/// Every replay that is shown, in order.
pub fn levers() -> Vec<Lever> {
    let named = |name: &str| Lever { name: name.into(), ..Lever::default() };
    let keep = vec![("Bash", 0.991), ("WebFetch", 0.953)];
    let keep_agents = vec![("Bash", 0.993), ("WebFetch", 0.953)];
    let mut all = parts();
    let ceiling = |limit: i32, rest: &Lever| Lever {
        name: format!("{}{limit}k", rest.name),
        ceiling: Some(f64::from(limit) * 1000.0),
        ..rest.clone()
    };
    let plain = named("ceiling ");
    let rework = Lever { rework_calls: 5.0, ..named("ceiling + rework ") };
    let built_in = Lever { built_in: true, ..named("built-in compaction at ") };
    for limit in [60, 80, 100, 150, 200, 300] {
        all.push(ceiling(limit, &plain));
    }
    for limit in [100, 150, 200, 300] {
        all.push(ceiling(limit, &rework));
    }
    for limit in [150, 200, 300] {
        all.push(ceiling(limit, &built_in));
    }
    all.push(Lever {
        keep: keep.clone(),
        keep_agents: keep_agents.clone(),
        ..named("shorter tool results") });
    all.push(Lever { merge: 2, ..named("merge reads, 2 into 1") });
    all.push(Lever { merge: 4, ..named("merge reads, 4 into 1") });
    all.push(Lever { prefix: 0.75, ..named("fixed prefix -25%") });
    for size in [10, 15, 20] {
        let agents = Lever {
            agent_prefix: Some(f64::from(size) * 1000.0),
            ..named(&format!("subagents start at {size}k"))
        };
        all.push(agents.clone());
        all.push(Lever {
            name: format!("  and a 200k ceiling, {size}k"),
            ceiling: Some(200_000.0),
            ..agents
        });
    }
    let rest = Lever { keep, keep_agents, merge: 2, prefix: 0.75, ..Lever::default() };
    all.push(Lever { name: "all but a ceiling".into(), ..rest.clone() });
    let combined = Lever { name: "all + rework, ceiling ".into(), rework_calls: 5.0, ..rest };
    for limit in [60, 80, 100, 150, 200, 300] {
        all.push(ceiling(limit, &combined));
    }
    all
}

pub fn simulation(loaded: &Loaded, days: u64, as_json: bool) -> anyhow::Result<String> {
    let sessions = &loaded.sessions;
    let ratio = chars_per_token(sessions);
    let mut summaries: Vec<f64> =
        sessions.iter().flat_map(|s| &s.summaries).map(|c| *c as f64 / ratio).collect();
    let measured = summaries.len() >= 5;
    let summary = if measured { median(&mut summaries) } else { 5_000.0 };
    let assumed = Assumed {
        summary,
        handoff: 4_000.0,
        chars_per_token: ratio,
        built_in: after_compaction(sessions, ratio).unwrap_or(60_000.0),
        rework_added: 2_000.0,
        rework_output: 300.0,
    };
    let real = reported(sessions);
    let base = replay(sessions, &Lever::default(), &assumed);
    let off = (base.cost() / real.cost().max(1.0) - 1.0) * 100.0;
    let assumptions = vec![
        format!("Weights: cache read x{READ_LOW} on Opus and Sonnet 5.5 and 5.6 and x{READ} on others, cache write x{WRITE}, output x{OUTPUT}, plain input x1; writes that last an hour x{WRITE_1H}. COST counts cache reads at their price; WHOLE as plain input. Which one a plan's limit uses is not published."),
        "Fewer calls: that part of the calls of subagents is left out, evenly. What they return and write stays and arrives with the next call. Whether the model can ask for that much at once is not known.".into(),
        "Less output of subagents: only what they write is cheaper; the context keeps its size.".into(),
        "Window of main sessions or of subagents: compacts only those, as built-in compaction does.".into(),
        format!(
            "Ceiling: compact before a call would pass it. Each time costs one call that reads the whole context and writes a {} summary ({}), then the prefix, the summary and a {} handoff are written to the cache again. No compaction that would free under {}, so a large prefix raises the real ceiling.",
            short(summary),
            if measured { "median of your real ones" } else { "assumed" },
            short(assumed.handoff),
            short(MIN_GAIN)
        ),
        format!(
            "Built-in compaction: leaves {} besides the prefix, {}, instead of summary + handoff.",
            short(assumed.built_in),
            if after_compaction(sessions, ratio).is_some() { "the median after your real ones" } else { "assumed" }
        ),
        "Rework: 5 more calls after each compaction to find things again, each adding 2k tokens and 300 of output.".into(),
        "Shorter results use the savings measured on real output: Bash 0.9% in main sessions and 0.7% in subagents, WebFetch 4.7%, WebSearch and Read 0%.".into(),
        "Subagents that start at a size: only the fixed prefix shrinks, not their first prompt, with the same share read from cache. No call is added for the tools or instructions left out.".into(),
        "Merged reads: consecutive calls that only read become one; what they return and write stays the same. Some need the previous answer, so this is an upper limit.".into(),
        "Cache misses happen at the same calls as in the real sessions. The model is assumed to work the same way.".into(),
        format!("Tool results are measured in characters, {ratio:.1} per token, fitted to the real growth."),
    ];
    let quality = "This counts tokens only. It says nothing about the quality of the answers.";
    let change = |new: f64, old: f64| if old > 0.0 { (new / old - 1.0) * 100.0 } else { 0.0 };
    let rows: Vec<(Lever, Totals)> =
        levers().into_iter().map(|l| (l.clone(), replay(sessions, &l, &assumed))).collect();
    if as_json {
        return Ok(serde_json::to_string_pretty(&json!({
            "days": days,
            "sessions": sessions.len(),
            "real": real,
            "baseline_error_percent": off,
            "levers": rows.iter().map(|(lever, t)| json!({
                "name": lever.name,
                "total": t,
                "cache_read_percent": change(t.cache_read, base.cache_read),
                "cache_write_percent": change(t.cache_write, base.cache_write),
                "output_percent": change(t.output, base.output),
                "cost_percent": change(t.cost(), base.cost()),
                "cost_reads_whole_percent": change(t.cost_reads_whole(), base.cost_reads_whole()),
            })).collect::<Vec<_>>(),
            "assumptions": assumptions,
            "quality": quality,
        }))?);
    }
    let mut out = String::new();
    writeln!(
        out,
        "Replay of {} real sessions, {} calls, last {days} days. {quality}",
        sessions.len(),
        real.calls
    )?;
    writeln!(out, "With nothing changed the replay is {:.2}% off the real cost.", off.abs())?;
    let largest = sessions
        .iter()
        .map(|s| reported(std::slice::from_ref(s)).cost())
        .fold(0.0, f64::max);
    writeln!(
        out,
        "The largest session is {:.0}% of the cost, so it weighs that much in every row.",
        largest / real.cost().max(1.0) * 100.0
    )?;
    writeln!(
        out,
        "{:<32} {:>6} {:>7} {:>7} {:>7} {:>7} {:>7} {:>8} {:>9}",
        "change", "calls", "read", "write", "output", "COST", "WHOLE", "ctx/call", "compacted"
    )?;
    for (lever, t) in &rows {
        writeln!(
            out,
            "{:<32} {:>6.0} {:>+6.0}% {:>+6.0}% {:>+6.0}% {:>+6.0}% {:>+6.0}% {:>8} {:>9}",
            lever.name,
            t.calls,
            change(t.cache_read, base.cache_read),
            change(t.cache_write, base.cache_write),
            change(t.output, base.output),
            change(t.cost(), base.cost()),
            change(t.cost_reads_whole(), base.cost_reads_whole()),
            short(t.context_per_call()),
            t.compactions
        )?;
    }
    write!(out, "Assumptions:")?;
    for line in assumptions {
        write!(out, "\n- {line}")?;
    }
    Ok(out)
}

/// 1234567 as 1.2M.
pub fn short(tokens: f64) -> String {
    match tokens {
        t if t >= 999_950_000.0 => format!("{:.2}B", t / 1e9),
        t if t >= 999_500.0 => format!("{:.1}M", t / 1e6),
        t if t >= 1_000.0 => format!("{:.0}k", t / 1e3),
        t => format!("{t:.0}"),
    }
}
