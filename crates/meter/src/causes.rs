//! Which chats spent the most, and what Memorie does about them now.

use std::collections::HashMap;
use std::fmt::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::earlier;
use crate::read::{Call, LIGHT_MARK, WHOLE_MARK};
use crate::report::short;
use crate::savings::Savings;
use crate::totals::median;

/// The cache of a subagent lasts this many seconds.
const LASTS: f64 = 300.0;
/// Smaller ones are left out of the text.
const LEAST: f64 = 3.0;
/// Lines of the text.
const LINES: usize = 4;

/// Kinds of chat. The person's own agents are told together, so that no name of theirs is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Type {
    Main,
    GeneralPurpose,
    Claude,
    Explore,
    Plan,
    Fork,
    Light,
    Full,
    Own,
}

impl Type {
    pub fn of(agent: Option<&str>) -> Self {
        let Some(agent) = agent else { return Self::Main };
        match agent {
            "general-purpose" => Self::GeneralPurpose,
            "claude" => Self::Claude,
            "Explore" => Self::Explore,
            "Plan" => Self::Plan,
            "fork" => Self::Fork,
            "memorie-light" => Self::Light,
            "memorie-full" => Self::Full,
            _ => Self::Own,
        }
    }

    /// The name of its file, if one can be in the place of the built-in agent.
    fn file(self) -> Option<&'static str> {
        Some(match self {
            Self::GeneralPurpose => "general-purpose",
            Self::Claude => "claude",
            Self::Explore => "Explore",
            Self::Plan => "Plan",
            Self::Fork => "fork",
            Self::Light => "memorie-light",
            Self::Full => "memorie-full",
            Self::Main | Self::Own => return None,
        })
    }
}

/// What Memorie has installed now.
#[derive(Debug, Default)]
pub struct Now {
    /// A window in the settings, for every chat.
    window: bool,
    /// Agents of Memorie by the name they answer to: whether they begin light, and whether they compact earlier.
    agents: HashMap<&'static str, (bool, bool)>,
}

impl Now {
    pub fn read(base: &Path, window: bool) -> Self {
        let every = [Type::GeneralPurpose, Type::Claude, Type::Explore, Type::Plan, Type::Fork, Type::Light, Type::Full];
        let agents = every.into_iter().filter_map(Type::file).filter_map(|name| {
            let text = std::fs::read_to_string(base.join("agents").join(format!("{name}.md"))).ok()?;
            let light = text.contains(LIGHT_MARK);
            let ours = light || text.contains(WHOLE_MARK) || name.starts_with("memorie-");
            ours.then(|| (name, (light, earlier::window(&text).is_some())))
        });
        Now { window, agents: agents.collect() }
    }
}

/// One kind of chat, since Memorie was installed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Cause {
    /// `main`, the type of a subagent, or `other subagents`.
    pub chats: &'static str,
    pub runs: usize,
    pub calls: usize,
    pub tokens: u64,
    /// Of all that was spent.
    pub percent: f64,
    /// Median context of the first call.
    pub start: f64,
    /// How many of them began light.
    pub began_light: usize,
    /// What Memorie does now to new ones.
    pub begin_light_now: bool,
    pub compact_earlier_now: bool,
}

#[derive(Debug, Default)]
struct Sum {
    calls: usize,
    tokens: u64,
    starts: Vec<f64>,
    light: usize,
}

/// By folder of the project and kind of chat.
#[derive(Debug, Default)]
pub struct Sums(HashMap<(String, Type), Sum>);

impl Sums {
    pub fn add(&mut self, folder: &str, kind: Type, calls: usize, tokens: u64, start: f64, light: bool) {
        if calls == 0 {
            return;
        }
        let sum = self.0.entry((folder.to_owned(), kind)).or_default();
        sum.calls += calls;
        sum.tokens += tokens;
        sum.starts.push(start);
        sum.light += usize::from(light);
    }

    /// The largest first, in one folder or in all.
    pub fn largest(&self, folder: Option<&str>, spent: u64, now: &Now) -> Vec<Cause> {
        let mut all = HashMap::<Type, Sum>::new();
        for ((_, kind), sum) in self.0.iter().filter(|((place, _), _)| folder.is_none_or(|folder| place == folder)) {
            let of = all.entry(*kind).or_default();
            of.calls += sum.calls;
            of.tokens += sum.tokens;
            of.starts.extend(&sum.starts);
            of.light += sum.light;
        }
        let mut causes: Vec<Cause> = all.into_iter().map(|(kind, mut sum)| {
            let (light, early) = kind.file().and_then(|name| now.agents.get(name)).copied().unwrap_or_default();
            Cause {
                chats: kind.file().unwrap_or(if kind == Type::Main { "main" } else { "other subagents" }),
                runs: sum.starts.len(),
                calls: sum.calls,
                tokens: sum.tokens,
                percent: sum.tokens as f64 / spent.max(1) as f64 * 100.0,
                start: median(&mut sum.starts),
                began_light: sum.light,
                begin_light_now: light,
                compact_earlier_now: early || now.window,
            }
        }).collect();
        causes.sort_by(|a, b| b.tokens.cmp(&a.tokens).then(a.chats.cmp(b.chats)));
        causes
    }
}

/// Calls of subagents that came after their cache was gone and wrote it again.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Waits {
    pub calls: usize,
    pub rewritten: u64,
}

impl Waits {
    pub fn note(&mut self, before: &Call, call: &Call) {
        let known = before.ended > 0.0 && call.began - before.ended > LASTS;
        if known && call.cache_write > call.cache_read && !crate::sim::starts_over(call, before.context()) {
            self.calls += 1;
            // What came new had to be written in any case.
            self.rewritten += (before.context() - call.cache_read).clamp(0.0, call.cache_write) as u64;
        }
    }

    pub fn add(&mut self, more: &Waits) {
        self.calls += more.calls;
        self.rewritten += more.rewritten;
    }
}

pub fn text(out: &mut String, found: &Savings) -> std::fmt::Result {
    let causes: Vec<&Cause> = found.causes.iter().filter(|cause| cause.percent >= LEAST).take(LINES).collect();
    if causes.is_empty() {
        return Ok(());
    }
    writeln!(out, "Where your tokens went, by kind of chat (measured), and what Memorie does to new ones now:")?;
    for cause in causes {
        let name = match cause.chats {
            "main" => "main chats".to_owned(),
            "other subagents" => "other subagents".to_owned(),
            name => format!("'{name}' subagents"),
        };
        let light = match cause.began_light {
            _ if cause.chats == "main" => String::new(),
            0 => ", none light".into(),
            some if some == cause.runs => ", all light".into(),
            some => format!(", {some} light"),
        };
        let now = match (cause.begin_light_now, cause.compact_earlier_now) {
            (true, true) => "begin light and compact earlier",
            (true, false) => "begin light",
            (false, true) => "compact earlier, same start",
            (false, false) => "no change",
        };
        writeln!(
            out,
            "  {:.0}% {name}: {} with {} calls of {} on average, starting at {}{light}. Now: {now}",
            cause.percent,
            cause.runs,
            cause.calls,
            short(cause.tokens as f64 / cause.calls.max(1) as f64),
            short(cause.start)
        )?;
    }
    if found.waits.calls > 0 {
        writeln!(
            out,
            "  Among them, {} written to the cache again by subagents that had waited over 5 minutes, in {} calls ({:.1}% of the tokens, at the price of new ones)",
            short(found.waits.rewritten as f64),
            found.waits.calls,
            found.waits.rewritten as f64 / found.spent.max(1) as f64 * 100.0
        )?;
    }
    Ok(())
}
