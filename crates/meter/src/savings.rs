//! What Memorie saved, from the usage of real runs and against itself.
//!
//! Every call sends the start of its run again: instructions, tools and skills.
//! A light agent starts smaller, so each of its calls sent that much less than
//! an ordinary subagent would have. How that one would have started comes from
//! the user's own ordinary runs, without what Memorie adds to them: their
//! median start, or less if the session that launched the light agent was
//! itself smaller than usual.
//!
//! A command output that the hook shortened was sent shorter, and so was every
//! later call until the chat was compacted. The hook noted how long it was.
//!
//! A chat that Claude Code compacted because of a window that Memorie set sent less from then on: see `earlier.rs`.
//!
//! What it cost is taken off: calls that only used Memorie, agents with every tool that a light one started,
//! light runs that had to be done again, and all the text Memorie put in
//! any chat, for as many calls as it stayed there.
//!
//! What was spent is what the provider reported, once per call. Both count
//! every token alike: new, written to the cache, read from it, or answered.
//!
//! Both sides count from the install of the savings. What Memorie added before
//! is told apart, since there was nothing yet to set against it.

use std::collections::HashMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::causes::{self, Cause, Now, Type, Waits};
use crate::cuts::Cuts;
use crate::earlier::{self, Spared, Step, Windows};
use crate::read::{self, Call, Session};
use crate::report::short;
use crate::totals::{OUTPUT, READ_WHOLE, WRITE, WRITE_1H, median, reported};

/// Fewer runs than this on a side are not enough to compare.
pub const MIN_RUNS: usize = 20;

/// Built-in agents with every default tool: the ones a light agent stands in for.
/// Memorie's own `general-purpose` starts like them and counts with them.
/// Forks, workflow steps and the user's own agents start differently for other
/// reasons.
const ORDINARY: [&str; 4] = ["general-purpose", "claude", "Explore", "Plan"];
/// Agents with every tool, which a light one can ask for.
const FULL: [&str; 3] = ["claude", "full", "memorie-full"];
/// Light agents whose instructions may not be in the transcript.
const LIGHT: [&str; 4] =
    ["memorie-light", "memorie-worker", "memorie-explorer", "memorie-general-purpose"];
/// Fitted to how much real chats grew. Only used for the text Memorie adds.
pub const CHARS_PER_TOKEN: f64 = 2.2;

/// For the outputs that Memorie shortened. High on purpose, so that it claims less.
const CUT_CHARS_PER_TOKEN: f64 = 4.0;
/// Changes when the cached facts change their meaning.
const VERSION: u32 = 5;

/// What a project, or all of them, spent and saved since Memorie was installed, in tokens.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Totals {
    /// Every token the provider reported, once per call.
    pub spent: u64,
    /// What Memorie avoided less what it added. Negative if it added more.
    pub saved: i64,
    /// The parts of it: subagents that began light, earlier compaction, shorter outputs, and what Memorie added,
    /// which is not above 0.
    pub parts: [i64; 4],
}

impl Totals {
    /// Part of what would have been spent that was saved. `None` when nothing was.
    pub fn percent(&self) -> Option<f64> {
        (self.saved > 0).then(|| self.saved as f64 / (self.spent as f64 + self.saved as f64) * 100.0)
    }
}

/// Spent, saved and percent in one line.
pub fn line(totals: &Totals) -> String {
    let spent = short(totals.spent as f64);
    match totals.percent() {
        Some(percent) if percent < 0.1 => format!("Spent {spent} tokens, saved about {} (under 0.1%, estimated).", short(totals.saved as f64)),
        Some(percent) => format!("Spent {spent} tokens, saved about {} ({percent:.1}%, estimated).", short(totals.saved as f64)),
        None if totals.saved < 0 => format!(
            "Spent {spent} tokens. No saving yet: Memorie has added {} more than it saved.",
            short(-(totals.saved as f64))
        ),
        None => format!("Spent {spent} tokens. No saving yet."),
    }
}

/// One kind of subagent run.
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Side {
    pub runs: usize,
    pub calls: usize,
    /// Median context of the first call.
    pub start: f64,
    /// Median weighted cost of a run, with cache reads at their price and whole.
    pub run_cost: f64,
    pub run_cost_reads_whole: f64,
    /// Weighted cost of all runs divided by their calls.
    pub call_cost: f64,
    pub call_cost_reads_whole: f64,
}

/// The same tokens as they were sent, and weighted with cache reads at their
/// price and whole.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Tokens {
    pub sent: f64,
    pub weighted: f64,
    pub weighted_reads_whole: f64,
}

impl Tokens {
    pub fn times(self, by: f64) -> Self {
        Tokens {
            sent: self.sent * by,
            weighted: self.weighted * by,
            weighted_reads_whole: self.weighted_reads_whole * by,
        }
    }

    pub fn add(&mut self, more: Tokens) {
        self.sent += more.sent;
        self.weighted += more.weighted;
        self.weighted_reads_whole += more.weighted_reads_whole;
    }
}

/// What the net saving is made of.
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Parts {
    /// Smaller starts of light agents. Negative if they started larger.
    pub smaller_starts: Tokens,
    /// What was cut from command outputs, on every call that would have carried it (estimated from its length).
    pub shortened: Tokens,
    pub shortened_outputs: usize,
    /// What calls did not send because Memorie had the chat compacted earlier, less the summary calls and what was
    /// read again (estimated). Negative if that cost more.
    pub earlier: Tokens,
    pub earlier_compactions: usize,
    /// Already taken off it.
    pub earlier_summaries: Tokens,
    pub read_again: Tokens,
    /// Taken off: the starts of agents with every tool that light ones launched.
    pub full_agents: Tokens,
    pub full_agent_runs: usize,
    /// Taken off: everything sent by light runs that stopped for lack of a tool.
    pub done_again: Tokens,
    pub done_again_runs: usize,
    /// Taken off: what Memorie added to every chat (estimated from its length).
    pub added: Tokens,
    /// The same before the savings were installed. In no net figure.
    pub added_before: Tokens,
}

impl Parts {
    fn net(&self, of: fn(&Tokens) -> f64) -> f64 {
        of(&self.smaller_starts) + of(&self.shortened) + of(&self.earlier) - of(&self.full_agents) - of(&self.done_again) - of(&self.added)
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Savings {
    pub light: Side,
    pub ordinary: Side,
    /// Median start an ordinary subagent would have had in place of each light one.
    pub replaced_start: Option<f64>,
    pub parts: Parts,
    /// Every token the provider reported since then, once per call.
    pub spent: u64,
    /// Part of what would have been spent that was saved. `None` when nothing was.
    pub percent: Option<f64>,
    /// Tokens not sent, most of them cache reads, less everything taken off.
    /// Negative if Memorie added more. `None` until there is something to count: a
    /// light agent and enough ordinary runs to know their usual start, a
    /// shortened output, or what Memorie added.
    pub net_tokens: Option<f64>,
    /// The same weighted by price, in tokens of plain input.
    pub net_weighted: Option<f64>,
    /// The same if the plan counts cache reads whole.
    pub net_weighted_reads_whole: Option<f64>,
    /// When the savings were installed, in seconds since 1970: what is counted
    /// starts there. `None` counts everything.
    pub since: Option<f64>,
    /// Both sides have enough runs to compare them.
    pub comparable: bool,
    /// Which chats spent the most, and what Memorie does about them now.
    pub causes: Vec<Cause>,
    /// Subagents that wrote their context again because it waited too long.
    pub waits: Waits,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
enum Kind {
    Main,
    Light,
    Ordinary,
    Other,
}

/// Facts of one transcript. Numbers and opaque ids, never text.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Run {
    kind: Kind,
    /// It began before the savings were installed.
    old: bool,
    /// It had every tool.
    full: bool,
    first: String,
    calls: usize,
    start: f64,
    /// Part of the start that Memorie added.
    own_start: f64,
    /// Context of the first call of the session that launched it.
    parent: Option<f64>,
    /// The call that launched it.
    by: Option<String>,
    launched: Vec<String>,
    handed_back: bool,
    whole: Tokens,
    /// Weight of one token of the start, added up over the calls.
    carried: Tokens,
    /// What Memorie added, added up over the calls that sent it. In a light run
    /// only what came after the start, which already counts.
    added: Tokens,
    /// The part of it that was sent before the savings were installed is here instead.
    added_before: Tokens,
    shortened: Tokens,
    shortened_outputs: usize,
    /// It has the instructions of an agent of Memorie.
    ours: bool,
    model: String,
    /// How large it was each time it was compacted for its size.
    full_at: Vec<f64>,
    /// Its calls, if any was sent after such a compaction since then.
    steps: Vec<Step>,
    kind_name: Type,
    waits: Waits,
    /// Its calls since then: a hash of the id and the tokens of each.
    log: Vec<(u64, u64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    size: u64,
    changed: u64,
    run: Option<Run>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Cache {
    version: u32,
    since: Option<f64>,
    /// Each window that Memorie had in the settings.
    windows: Vec<f64>,
    files: HashMap<String, Entry>,
}

/// Everything known about the transcripts still on disk.
#[derive(Debug, Default)]
pub struct Measured {
    /// Each with the folder of its project.
    runs: Vec<(String, Run)>,
    /// What each of those folders spent.
    spent: HashMap<String, u64>,
    since: Option<f64>,
    windows: Windows,
    causes: causes::Sums,
    now: Now,
}

/// Reads the transcripts of the user whose home folder is `home`. Only changed
/// ones are read again, so it is fast after the first time.
pub fn measured(home: &Path) -> Measured {
    look(home, true)
}

/// The same as last measured: it reads no transcript, so it is always fast.
pub fn known(home: &Path) -> Measured {
    look(home, false)
}

fn look(home: &Path, news: bool) -> Measured {
    let own = std::env::var_os("HOME").is_some_and(|mine| Path::new(&mine) == home);
    let base = std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|dir| own && !dir.is_empty())
        .map_or_else(|| home.join(".claude"), PathBuf::from);
    measure_with(&base, store::data_dir().ok().as_deref(), news)
}

/// Savings of the user whose home folder is `home`, in all projects or in one.
pub fn savings(home: &Path, project: Option<&Path>) -> Savings {
    measured(home).of(project)
}

/// The window that Memorie has now in the settings in `base`, and the person's own.
fn windows(base: &Path, data: Option<&Path>) -> (Option<f64>, Option<f64>) {
    let json = |file: &Path| serde_json::from_slice::<serde_json::Value>(&std::fs::read(file).ok()?).ok();
    let settings = base.join("settings.json");
    let notes = data.and_then(|data| json(&data.join("savings.json")));
    let ours = notes.and_then(|notes| notes.get(settings.to_str()?)?["keys"]["autoCompactWindow"].as_f64());
    // Settings with comments are not read: then the default of Claude Code is taken, or what other chats show.
    let set = json(&settings).and_then(|settings| settings["autoCompactWindow"].as_f64());
    (ours, set.filter(|set| Some(*set) != ours))
}

/// When `memorie install claude` added the savings to the settings in `base`.
fn installed(base: &Path, data: &Path) -> Option<f64> {
    let file = data.join("savings.json");
    let notes: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).ok()?).ok()?;
    let about = notes.get(base.join("settings.json").to_str()?)?;
    about.get("since").and_then(serde_json::Value::as_f64).or_else(|| {
        // Earlier versions did not note it, but wrote this file then.
        let changed = file.metadata().ok()?.modified().ok()?;
        Some(changed.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs() as f64)
    })
}

pub fn measure(base: &Path, data: Option<&Path>) -> Measured {
    measure_with(base, data, true)
}

/// Without `news` it uses what it knew, also of files that changed since.
fn measure_with(base: &Path, data: Option<&Path>, news: bool) -> Measured {
    let since = data.and_then(|data| installed(base, data));
    let file = data.map(|dir| dir.join(format!("savings-{:016x}.json", hash(base))));
    let mut cache = file
        .as_ref()
        .and_then(|file| std::fs::read(file).ok())
        .and_then(|bytes| serde_json::from_slice::<Cache>(&bytes).ok())
        .filter(|cache| cache.version == VERSION && cache.since == since)
        .unwrap_or(Cache { version: VERSION, since, ..Cache::default() });

    let root = base.join("projects");
    let mut runs = Vec::new();
    let mut kept = std::collections::HashSet::new();
    let mut stale = Vec::new();
    for path in read::transcripts(&root, SystemTime::UNIX_EPOCH, None) {
        let Ok(about) = path.metadata() else { continue };
        let changed = about
            .modified()
            .ok()
            .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |time| time.as_millis() as u64);
        // Paths hold names of people and projects, so only a hash is kept.
        let key = format!("{:016x}", hash(&path));
        kept.insert(key.clone());
        let size = about.len();
        if let Some(entry) = cache.files.get(&key)
            && (!news || (entry.size, entry.changed) == (size, changed))
        {
            runs.extend(entry.run.clone().map(|run| (project_of(&root, &path), run)));
        } else if news {
            stale.push((path, key, size, changed));
        }
    }
    let (ours, person) = windows(base, data);
    let mut fresh = false;
    if let Some(window) = ours.filter(|window| !cache.windows.contains(window)) {
        cache.windows.push(window);
        fresh = true;
    }
    let cuts = data.filter(|_| !stale.is_empty()).map(Cuts::read).unwrap_or_default();
    // In parts, so that only the text of a few files is ever held.
    for part in stale.chunks(64) {
        let paths: Vec<PathBuf> = part.iter().map(|(path, ..)| path.clone()).collect();
        for ((path, key, size, changed), read) in part.iter().zip(read::parse(&paths)) {
            // One that cannot be read, or is not described yet, is asked again next time.
            let Some((session, _)) = read else { continue };
            let Some(origin) = Origin::of(path) else { continue };
            let run = facts(&session, origin, since, &cuts, path);
            runs.extend(run.clone().map(|run| (project_of(&root, path), run)));
            cache.files.insert(key.clone(), Entry { size: *size, changed: *changed, run });
            fresh = true;
        }
    }
    let before = cache.files.len();
    cache.files.retain(|key, _| kept.contains(key));
    fresh |= cache.files.len() != before;
    if fresh && news && let Some(file) = &file {
        // Without a cache the next time is slower, nothing else.
        let _ = save(file, &cache);
    }
    // A resumed run is copied to another file: only its longest copy counts.
    runs.sort_by(|(_, a): &(String, Run), (_, b)| a.first.cmp(&b.first).then(b.calls.cmp(&a.calls)));
    // Two copies may go on differently, so what they spent is told apart call by call.
    let mut spent = HashMap::new();
    let mut seen = std::collections::HashSet::new();
    let mut causes = causes::Sums::default();
    for (folder, run) in &mut runs {
        let news: Vec<u64> = std::mem::take(&mut run.log).into_iter().filter(|(id, _)| seen.insert(*id)).map(|(_, tokens)| tokens).collect();
        let sum: u64 = news.iter().sum();
        causes.add(folder, run.kind_name, news.len(), sum, run.start, run.kind == Kind::Light);
        *spent.entry(folder.clone()).or_default() += sum;
    }
    runs.dedup_by(|(_, a), (_, b)| a.first == b.first);
    let mut windows = Windows { chats: cache.windows, person, ..Windows::default() };
    windows.learn(runs.iter().map(|(_, run)| (run.model.as_str(), run.ours, run.full_at.as_slice())));
    Measured { runs, spent, since, windows, causes, now: Now::read(base, ours.is_some()) }
}

/// The folder of the project a transcript belongs to.
fn project_of(root: &Path, path: &Path) -> String {
    let inside = path.strip_prefix(root).ok().and_then(|path| path.components().next());
    inside.map(|part| part.as_os_str().to_string_lossy().into_owned()).unwrap_or_default()
}

fn save(file: &Path, cache: &Cache) -> anyhow::Result<()> {
    if let Some(dir) = file.parent() {
        store::private_dir(dir)?;
    }
    let draft = file.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&draft, serde_json::to_vec(cache)?)?;
    std::fs::rename(&draft, file).inspect_err(|_| {
        let _ = std::fs::remove_file(&draft);
    })?;
    Ok(())
}

/// FNV-1a: the same on every version, unlike the standard hasher.
fn hash(path: &Path) -> u64 {
    hash_text(&path.to_string_lossy())
}

pub fn hash_text(text: &str) -> u64 {
    text.bytes()
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3))
}

/// `project/session/subagents/…` was launched by `project/session.jsonl`.
fn parent(transcript: &Path) -> Option<PathBuf> {
    let folder = transcript.ancestors().find(|dir| dir.ends_with("subagents"))?.parent()?;
    Some(folder.with_extension("jsonl"))
}

/// What Claude Code notes next to the transcript of a subagent.
struct Origin {
    /// `None` for a conversation of the user.
    agent: Option<String>,
    built_in: bool,
    by: Option<String>,
    parent: Option<f64>,
}

impl Origin {
    /// `None` if it is a subagent without its description.
    fn of(transcript: &Path) -> Option<Origin> {
        let Some(session) = parent(transcript) else {
            return Some(Origin { agent: None, built_in: false, by: None, parent: None });
        };
        let about = std::fs::read(transcript.with_extension("meta.json")).ok()?;
        let about: serde_json::Value = serde_json::from_slice(&about).ok()?;
        Some(Origin {
            agent: Some(about.get("agentType")?.as_str()?.to_string()),
            // Older versions did not say it, when nothing else had these names.
            built_in: about.get("isBuiltIn").is_none_or(|is| is == true),
            by: about.get("toolUseId").and_then(|id| id.as_str()).map(str::to_string),
            parent: read::start(&session),
        })
    }

    fn kind(&self, session: &Session) -> Kind {
        let Some(agent) = &self.agent else { return Kind::Main };
        // An agent from a plugin has the name of the plugin first.
        let name = agent.rsplit(':').next().unwrap_or(agent);
        // A light agent has the name of a built-in one: its own instructions tell.
        if session.light || LIGHT.contains(&name) {
            Kind::Light
        } else if session.whole || self.built_in && ORDINARY.contains(&agent.as_str()) {
            Kind::Ordinary
        } else {
            Kind::Other
        }
    }
}

/// Weight of a token of the context of `call` of which `hit` was in the cache.
fn weight(call: &Call, hit: f64) -> Tokens {
    let new = call.input + call.cache_write;
    let plain = if new > 0.0 { call.input / new } else { 0.0 };
    let hour = call.hour_share();
    let write = WRITE * (1.0 - hour) + WRITE_1H * hour;
    let of = |read: f64| hit * read + (1.0 - hit) * (plain + (1.0 - plain) * write);
    Tokens { sent: 1.0, weighted: of(call.read_price()), weighted_reads_whole: of(READ_WHOLE) }
}

/// Price of a new token of `call`.
pub fn new_price(call: &Call) -> f64 {
    weight(call, 0.0).weighted
}

/// Everything that `call` processed.
fn whole(call: &Call) -> Tokens {
    let context = weight(call, (call.cache_read / call.context().max(1.0)).min(1.0)).times(call.context());
    let mut all = answered(call.output);
    all.add(context);
    all
}

fn answered(tokens: f64) -> Tokens {
    Tokens { sent: tokens, weighted: tokens * OUTPUT, weighted_reads_whole: tokens * OUTPUT }
}

fn facts(session: &Session, origin: Origin, since: Option<f64>, cuts: &Cuts, transcript: &Path) -> Option<Run> {
    let first = session.calls.first()?;
    let start = first.context();
    let kind = origin.kind(session);
    // A call without a time cannot be shown to be old, so it counts.
    let is_old = |call: &Call| since.is_some_and(|since| call.began > 0.0 && call.began < since);
    let total = reported([session]);
    let tokens = |chars: usize| chars as f64 / CHARS_PER_TOKEN;
    let own_tools = tokens(session.own_tools);
    let (mut carried, mut added) = (Tokens::default(), Tokens::default());
    let mut added_before = Tokens::default();
    let (mut held, mut before) = (0.0_f64, 0.0_f64);
    let (mut shortened, mut shortened_outputs, mut cut) = (Tokens::default(), 0, 0.0);
    let mut log = Vec::new();
    let (mut own, mut waits) = (vec![0.0; session.calls.len()], Waits::default());
    // Without that moment, a chat counts from the first sign of Memorie in it.
    let mut met = since.is_some() || session.own_tools > 0;
    for (at, call) in session.calls.iter().enumerate() {
        // The start comes first in every request, so it is the first part to be
        // read from cache, and what was not read was paid as new.
        carried.add(weight(call, (call.cache_read / start).min(1.0)));
        met |= call.own_chars > 0 || !call.shortened.is_empty();
        if met && !is_old(call) {
            log.push((hash_text(&call.id), (call.context() + call.output) as u64));
        }
        let hit = (call.cache_read / before.max(1.0)).min(1.0);
        if crate::sim::starts_over(call, before) {
            cut = 0.0;
        }
        if !is_old(call) {
            shortened.add(weight(call, hit).times(cut));
        }
        for shown in &call.shortened {
            let less = cuts.cut(&session.chat, *shown) as f64 / CUT_CHARS_PER_TOKEN;
            if !is_old(call) && less > 0.0 {
                shortened.add(weight(call, 0.0).times(less));
                shortened_outputs += 1;
            }
            cut += less;
        }
        if session.subagent && at > 0 && !is_old(call) {
            waits.note(&session.calls[at - 1], call);
        }
        let news = tokens(call.own_chars);
        if at == 0 && kind == Kind::Light {
            held += tokens(call.own_input);
            before = start;
            continue;
        }
        if at == 0 || crate::sim::starts_over(call, before) {
            held = if kind == Kind::Light { 0.0 } else { own_tools };
        }
        own[at] = held + news;
        let side = if is_old(call) { &mut added_before } else { &mut added };
        if call.only_own {
            side.add(whole(call));
        } else {
            side.add(weight(call, hit).times(held));
            side.add(weight(call, 0.0).times(news));
            side.add(answered(tokens(call.own_input)));
        }
        held += news + tokens(call.own_input);
        before = call.context();
    }
    let out: Vec<bool> = session.calls.iter().map(|call| is_old(call) || call.only_own).collect();
    Some(Run {
        ours: kind == Kind::Light || session.whole || origin.agent.as_deref() == Some("memorie-full"),
        model: session.model.clone(),
        full_at: (0..session.calls.len()).filter_map(|at| earlier::full(session, at)).collect(),
        steps: earlier::steps(session, &own, &out, transcript),
        kind_name: Type::of(origin.agent.as_deref()),
        waits,
        kind,
        old: is_old(first),
        full: origin.agent.is_some_and(|name| FULL.contains(&name.as_str())),
        first: first.id.clone(),
        calls: session.calls.len(),
        start,
        own_start: (own_tools + tokens(first.own_chars)).min(start),
        parent: origin.parent,
        by: origin.by,
        launched: if kind == Kind::Light { session.launched.clone() } else { Vec::new() },
        handed_back: session.handed_back,
        whole: Tokens {
            sent: total.input + total.cache_write + total.cache_read + total.output,
            weighted: total.cost(),
            weighted_reads_whole: total.cost_reads_whole(),
        },
        carried,
        added,
        added_before,
        shortened,
        shortened_outputs,
        log,
    })
}

impl Measured {
    pub fn of(&self, project: Option<&Path>) -> Savings {
        let folder = project
            .map(|dir| read::folder_name(&dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf())));
        self.compare(folder.as_deref())
    }

    /// What each project spent and saved, by the name of its folder: see [`crate::folder_name`]. Together
    /// they are the total of all.
    pub fn totals_by_folder(&self) -> HashMap<String, Totals> {
        // One whose chats all go on from those of another still spent what came after.
        self.spent
            .keys()
            .map(|folder| (folder.clone(), self.compare(Some(folder)).totals()))
            .filter(|(_, totals)| totals.spent > 0)
            .collect()
    }

    /// The same for one project, or for all. `None` when there is no call since Memorie was installed.
    pub fn totals(&self, project: Option<&Path>) -> Option<Totals> {
        Some(self.of(project).totals()).filter(|totals| totals.spent > 0)
    }

    /// The usual start always comes from all the runs of the user.
    fn compare(&self, folder: Option<&str>) -> Savings {
        let every = || self.runs.iter().map(|(_, run)| run);
        let mine = || {
            self.runs
                .iter()
                .filter(|(place, _)| folder.is_none_or(|folder| place == folder))
                .map(|(_, run)| run)
        };
        let by_light: std::collections::HashSet<&str> =
            every().flat_map(|run| &run.launched).map(String::as_str).collect();
        let asked = |run: &Run| run.full && run.by.as_deref().is_some_and(|id| by_light.contains(id));
        let is_ordinary = |run: &&Run| run.kind == Kind::Ordinary && !asked(run);
        let is_light = |run: &&Run| run.kind == Kind::Light && !run.old;

        let usual: Vec<&Run> = every().filter(is_ordinary).collect();
        let bare = |run: &Run| run.start - run.own_start;
        let usual_start = median(&mut usual.iter().map(|run| bare(run)).collect::<Vec<_>>());
        // An ordinary subagent inherits from its session, so its start is a steady
        // part of it. The usual start alone would invent savings in small setups.
        let share = median(
            &mut usual
                .iter()
                .filter_map(|run| Some(bare(run) / run.parent?))
                .collect::<Vec<_>>(),
        );
        // Without its session there is no fair measure, so it saves nothing.
        let replaced = |run: &Run| {
            run.parent.map_or(run.start.min(usual_start), |parent| usual_start.min(share * parent))
        };

        let mut parts = Parts::default();
        let mut waits = Waits::default();
        for run in mine() {
            waits.add(&run.waits);
            parts.added.add(run.added);
            parts.shortened.add(run.shortened);
            parts.shortened_outputs += run.shortened_outputs;
            parts.added_before.add(run.added_before);
            // One that was done again is a waste as a whole.
            if !run.handed_back {
                let is_smaller = run.kind == Kind::Light && !run.old && usual.len() >= MIN_RUNS;
                let larger = if is_smaller { (replaced(run) - run.start).max(0.0) } else { 0.0 };
                let Spared { net, compactions, summaries, again } = earlier::spared(&run.steps, &run.model, run.ours, larger, &self.windows);
                parts.earlier.add(net);
                parts.earlier_compactions += compactions;
                parts.earlier_summaries.add(summaries);
                parts.read_again.add(again);
            }
            if run.old {
                continue;
            }
            if run.kind == Kind::Light && run.handed_back {
                parts.done_again.add(run.whole);
                parts.done_again_runs += 1;
            } else if run.kind == Kind::Light && usual.len() >= MIN_RUNS {
                parts.smaller_starts.add(run.carried.times(replaced(run) - run.start));
            } else if asked(run) {
                parts.full_agents.add(run.carried.times(run.start));
                parts.full_agent_runs += 1;
            }
        }
        let light = side(mine().filter(is_light));
        let ordinary = side(mine().filter(is_ordinary));
        let known = light.runs > 0 && usual.len() >= MIN_RUNS;
        let counts = known || parts.shortened.sent > 0.0 || parts.added.sent > 0.0 || parts.earlier_compactions > 0;
        let net = |of: fn(&Tokens) -> f64| counts.then(|| parts.net(of));
        let spent = match folder {
            Some(folder) => self.spent.get(folder).copied().unwrap_or_default(),
            None => self.spent.values().sum(),
        };
        let saved = parts.net(|part| part.sent).round() as i64;
        Savings {
            spent,
            percent: Totals { spent, saved, ..Totals::default() }.percent(),
            replaced_start: known.then(|| median(&mut mine().filter(is_light).map(replaced).collect::<Vec<_>>())),
            net_tokens: net(|part| part.sent),
            net_weighted: net(|part| part.weighted),
            net_weighted_reads_whole: net(|part| part.weighted_reads_whole),
            comparable: light.runs >= MIN_RUNS && ordinary.runs >= MIN_RUNS,
            since: self.since,
            light,
            ordinary,
            parts,
            causes: self.causes.largest(folder, spent, &self.now),
            waits,
        }
    }
}

impl Savings {
    pub fn totals(&self) -> Totals {
        let parts = &self.parts;
        let light = parts.smaller_starts.sent - parts.full_agents.sent - parts.done_again.sent;
        Totals {
            spent: self.spent,
            saved: parts.net(|part| part.sent).round() as i64,
            parts: [light, parts.earlier.sent, parts.shortened.sent, -parts.added.sent].map(|part| part.round() as i64),
        }
    }
}

fn side<'a>(runs: impl Iterator<Item = &'a Run> + Clone) -> Side {
    let middle = |value: fn(&Run) -> f64| median(&mut runs.clone().map(value).collect::<Vec<_>>());
    let calls: usize = runs.clone().map(|run| run.calls).sum();
    let each = |value: fn(&Run) -> f64| runs.clone().map(value).sum::<f64>() / calls.max(1) as f64;
    Side {
        runs: runs.clone().count(),
        calls,
        start: middle(|run| run.start),
        run_cost: middle(|run| run.whole.weighted),
        run_cost_reads_whole: middle(|run| run.whole.weighted_reads_whole),
        call_cost: each(|run| run.whole.weighted),
        call_cost_reads_whole: each(|run| run.whole.weighted_reads_whole),
    }
}

pub fn text(found: &Savings) -> Result<String, std::fmt::Error> {
    let mut out = String::new();
    let (light, ordinary, parts) = (&found.light, &found.ordinary, &found.parts);
    if found.spent == 0 && found.net_tokens.is_none() {
        let nothing = "No chats in Claude Code since Memorie was installed, so there is nothing to count yet.";
        if light.runs + ordinary.runs == 0 {
            return Ok(nothing.into());
        }
        writeln!(out, "{nothing}")?;
    } else {
        writeln!(out, "{}", line(&found.totals()))?;
    }
    if let Some(since) = found.since {
        writeln!(out, "Counted since the savings were installed, on {}.", day(since))?;
    }
    writeln!(out, "Spent is measured: every token Claude Code reports, once per call. Saved is partly estimated:")?;
    let known = found.replaced_start.is_some();
    match found.replaced_start {
        Some(replaced) => writeln!(
            out,
            "  {} {}: {} (median) where an ordinary one would have started at {}, on each of their calls (starts measured, the comparison estimated)",
            signed(parts.smaller_starts.sent),
            if parts.smaller_starts.sent < 0.0 { "because light agents started larger" } else { "not sent because light agents start smaller" },
            short(light.start),
            short(replaced)
        )?,
        None if light.runs == 0 => writeln!(out, "  0 from light agents: no light agent was used yet")?,
        None => writeln!(
            out,
            "  0 from light agents. Not enough data: {MIN_RUNS} ordinary runs are needed to know their usual start"
        )?,
    }
    writeln!(
        out,
        "  {} not sent because long command outputs were shortened, {} of them, on every call that would have carried them (sizes measured, tokens estimated)",
        short(parts.shortened.sent),
        parts.shortened_outputs
    )?;
    if parts.earlier_compactions > 0 {
        writeln!(
            out,
            "  {} because Memorie had long chats compacted earlier, {} times: what each later call would have sent until Claude Code compacted by itself (estimated), less {} for the summaries and {} for calls that only read again",
            signed(parts.earlier.sent),
            parts.earlier_compactions,
            short(parts.earlier_summaries.sent),
            short(parts.read_again.sent)
        )?;
    }
    for (runs, tokens, what) in [
        (parts.full_agent_runs, parts.full_agents.sent, "agents with every tool that light ones started"),
        (parts.done_again_runs, parts.done_again.sent, "light runs that lacked a tool and were done again"),
    ] {
        if runs > 0 {
            writeln!(out, "  {} for {what}: {runs} (measured)", signed(-tokens))?;
        }
    }
    writeln!(out, "  {} for what Memorie added: its text on every call that carried it (estimated) and the calls that only used it", signed(-parts.added.sent))?;
    if let (Some(price), Some(whole)) = (found.net_weighted, found.net_weighted_reads_whole) {
        writeln!(
            out,
            "Weighted by price, the saving is {} tokens of plain input; if your plan counts cache reads whole, {}.",
            signed(price),
            signed(whole)
        )?;
    }
    if found.since.is_some() && parts.added_before.sent > 0.5 {
        writeln!(out, "Before that day, Memorie added {} that are not in these figures (estimated).", short(parts.added_before.sent))?;
    }
    writeln!(
        out,
        "Not in these figures: new chats that carry on from an earlier one, since what they would have read without Memorie cannot be proven."
    )?;
    causes::text(&mut out, found)?;
    writeln!(
        out,
        "Subagent runs still on this computer: {} light ({} calls), {} ordinary ({} calls). Light ones are 'memorie-light' and, up to Memorie 0.1.2, its 'general-purpose'.",
        light.runs, light.calls, ordinary.runs, ordinary.calls
    )?;
    if !known && light.runs == 0 {
        out.truncate(out.trim_end().len());
        return Ok(out);
    }
    if !found.comparable {
        write!(
            out,
            "Before and after: not enough data. Each side needs {MIN_RUNS} runs; there are {} light and {} ordinary.",
            light.runs, ordinary.runs
        )?;
        return Ok(out);
    }
    writeln!(out, "Before and after, weighted cost with cache reads at their price | whole:")?;
    for (name, before, after) in [
        ("per call, average", (ordinary.call_cost, ordinary.call_cost_reads_whole), (light.call_cost, light.call_cost_reads_whole)),
        ("per run, median", (ordinary.run_cost, ordinary.run_cost_reads_whole), (light.run_cost, light.run_cost_reads_whole)),
    ] {
        let change = |old: f64, new: f64| if old > 0.0 { (new / old - 1.0) * 100.0 } else { 0.0 };
        writeln!(
            out,
            "  {name}: ordinary {} | {}, light {} | {} ({:+.0}% | {:+.0}%)",
            short(before.0),
            short(before.1),
            short(after.0),
            short(after.1),
            change(before.0, after.0),
            change(before.1, after.1)
        )?;
    }
    write!(out, "These are different tasks and projects, so part of that difference can come from the work itself.")?;
    Ok(out)
}

fn signed(tokens: f64) -> String {
    if tokens < -0.5 { format!("-{}", short(-tokens)) } else { short(tokens.max(0.0)) }
}

/// The day of a moment, as 2030-01-31, in UTC.
fn day(seconds: f64) -> String {
    // Days of the civil calendar, counting years from March.
    let days = (seconds / 86_400.0).floor() as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let date = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    format!("{:04}-{month:02}-{date:02}", era * 400 + year + i64::from(month <= 2))
}
