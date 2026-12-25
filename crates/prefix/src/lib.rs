//! What Claude Code sends before the person writes a word, what of it is ever used, and the
//! documented settings that turn the rest off. Reading is the default; only `--apply` writes.
mod change;
mod scan;
mod setup;
mod used;

use anyhow::{Context, Result, bail};
use change::{Change, Store};
use scan::{Run, Scan};
use setup::Setup;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;
pub use used::{Server, unused_servers};

const HELP: &str = "memorie prefix [--sessions N] [--days D] [--project DIR] [--home DIR] [--plan | --apply | --undo]
  (nothing)  what fills the start of every session, and what was never used
  --plan     the exact settings change, as a diff; writes nothing
  --apply    makes that change in ~/.claude/settings.json, with a backup
  --undo     puts the file back byte for byte, or takes back only that change if the file has others since
  --sessions how many recent sessions to look at (100)
  --days     only sessions of the last D days";

/// A source must have been offered in this many sessions before its lack of use means anything.
const ENOUGH: usize = 5;
/// A source counts as current if one of this many recent sessions of the same app carried it.
const RECENT: usize = 10;
/// Below this many tokens per call, a server the app adds is not worth a rule.
const SMALL: f64 = 100.0;
/// Characters per token when no session can calibrate it.
const ROUGH: f64 = 4.0;

struct Options {
    home: PathBuf,
    /// Claude Code's own folder.
    claude: PathBuf,
    project: PathBuf,
    sessions: usize,
    days: Option<u64>,
    mode: Mode,
    data: PathBuf,
}

#[derive(PartialEq)]
enum Mode {
    Show,
    Plan,
    Apply,
    Undo,
    Help,
}

fn options(args: &[String]) -> Result<Options> {
    let (mut home, mut project, mut sessions, mut mode) = (None, None, 100, Mode::Show);
    let mut days = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        let next = match arg.as_str() {
            "--home" => {
                home = Some(PathBuf::from(value()?));
                continue;
            }
            "--project" => {
                project = Some(PathBuf::from(value()?));
                continue;
            }
            "--days" => {
                days = Some(value()?.parse().context("--days needs a number")?);
                continue;
            }
            "--sessions" => {
                sessions = value()?.parse().context("--sessions needs a number")?;
                if sessions == 0 {
                    bail!("--sessions must be at least 1");
                }
                continue;
            }
            "--plan" => Mode::Plan,
            "--apply" => Mode::Apply,
            "--undo" => Mode::Undo,
            "--help" | "-h" => Mode::Help,
            other => bail!("unknown option {other}\n{HELP}"),
        };
        if mode != Mode::Show {
            bail!("choose only one of --plan, --apply and --undo");
        }
        mode = next;
    }
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let data = match (&home, var("MEMORIE_HOME")) {
        (None, Some(dir)) => dir,
        (Some(home), _) => home.join(".memorie"),
        (None, None) => var("HOME").context("HOME is not set")?.join(".memorie"),
    };
    // A folder asked for by hand is looked at as it is.
    let moved = var("CLAUDE_CONFIG_DIR").filter(|_| home.is_none());
    let home = match home {
        Some(home) => home,
        None => var("HOME").or_else(|| var("USERPROFILE")).context("HOME is not set")?,
    };
    let project = match project {
        Some(dir) => dir,
        None => std::env::current_dir()?,
    };
    let claude = moved.unwrap_or_else(|| home.join(".claude"));
    Ok(Options { home, claude, project, sessions, days, mode, data: data.join("prefix") })
}

pub fn command(args: &[String]) -> Result<String> {
    let options = options(args)?;
    let store =
        Store { settings: options.claude.join("settings.json"), dir: options.data.clone() };
    match options.mode {
        Mode::Help => return Ok(HELP.into()),
        Mode::Undo => {
            return Ok(if store.undo()? {
                "Settings restored byte for byte. Start a new session to use them."
            } else {
                "What --apply turned off is back. Your later changes stay. Start a new session to use them."
            }
            .into());
        }
        _ => {}
    }
    let report = analyse(&options);
    if options.mode == Mode::Show {
        return Ok(report.render());
    }
    if report.change.is_empty() {
        return Ok("Nothing to turn off: no removable source was offered in enough sessions and \
                   never used."
            .into());
    }
    let before = store.read()?.unwrap_or_default();
    let diff = change::diff(&before, &change::edit(&before, &report.change)?);
    if options.mode == Mode::Plan {
        return Ok(format!("{diff}\n{}\nNothing was written. `memorie prefix --apply` makes this \
                           change; `--undo` reverts it.", report.saving()));
    }
    store.apply(&report.change)?;
    Ok(format!(
        "{diff}\nApplied; the original is in {}. New sessions use it. `memorie prefix --undo` \
         reverts it.\n{}",
        options.data.join("before.json").display(),
        report.saving()
    ))
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Plugin(String),
    Skill(String),
    ProjectSkill(String),
    Bundled(String),
    AccountSkills,
    Server(String),
    /// Instructions of a server.
    Notes(String),
    Agents,
    Tool(String),
    File(String),
    Fixed(String),
}

impl Group {
    fn label(&self) -> String {
        match self {
            Group::Plugin(n) => format!("plugin {n}"),
            Group::Skill(n) => format!("personal skill {n}"),
            Group::ProjectSkill(n) => format!("project skill {n}"),
            Group::Bundled(n) => format!("bundled skill {n}"),
            Group::AccountSkills => "claude.ai account skills".into(),
            Group::Server(n) => format!("MCP server {n}"),
            Group::Agents => "built-in agents".into(),
            Group::Notes(n) => format!("instructions of MCP server {n}"),
            Group::Tool(n) => format!("built-in tool {n}"),
            Group::File(n) => format!("instructions {}", file_label(n)),
            Group::Fixed(n) => n.clone(),
        }
    }
}

/// Says which file it is without the names in the person's paths.
fn file_label(path: &str) -> String {
    let path = path.replace('\\', "/");
    let name = path.rsplit('/').next().unwrap_or_default().to_owned();
    if path.contains("/.claude/projects/") {
        format!("auto memory {name}")
    } else if path.contains("/.claude/") {
        format!("~/.claude {name}")
    } else {
        format!("project {name}")
    }
}

fn skill_group(name: &str, setup: &Setup) -> Group {
    match name.split_once(':') {
        Some(("anthropic-skills", _)) => Group::AccountSkills,
        Some((plugin, _)) => Group::Plugin(plugin.into()),
        None if setup.skills.contains_key(name) => Group::Skill(name.into()),
        None if setup.project_skills.contains_key(name) => Group::ProjectSkill(name.into()),
        None => Group::Bundled(name.into()),
    }
}

fn source_group(source: &str, setup: &Setup) -> Group {
    match source.split_once(':') {
        Some((kind @ ("mcp" | "note"), server)) => {
            let owner = setup.plugins.iter().find(|p| {
                server.starts_with(&format!("plugin_{}_", scan::server_key(&p.name)))
            });
            match owner {
                Some(plugin) => Group::Plugin(plugin.name.clone()),
                None if kind == "note" => Group::Notes(server.into()),
                None => Group::Server(server.into()),
            }
        }
        Some(("agent", agent)) => match agent.split_once(':') {
            Some((plugin, _)) => Group::Plugin(plugin.into()),
            None => Group::Agents,
        },
        Some(("tool", name)) => Group::Tool(name.into()),
        Some(("file", path)) => Group::File(path.into()),
        _ => Group::Fixed(source.into()),
    }
}

fn sizes(run: &Run, setup: &Setup) -> BTreeMap<Group, usize> {
    let mut out = BTreeMap::new();
    for (name, (size, _)) in &run.skills {
        *out.entry(skill_group(name, setup)).or_default() += size;
    }
    for (source, size) in &run.sources {
        *out.entry(source_group(source, setup)).or_default() += size;
    }
    out
}

struct Row {
    group: Group,
    tokens: f64,
    /// Main sessions that carried it.
    seen: usize,
    /// Sessions that used it; none when use cannot be observed.
    used: Option<usize>,
    /// Tokens it cost over the calls that carried it.
    total: f64,
    remove: bool,
    how: String,
}

struct Calibration {
    /// For models with too few recorded requests.
    ratio: f64,
    models: BTreeMap<String, f64>,
    sessions: usize,
    median: f64,
    p90: f64,
    worst: f64,
    /// Main sessions among them, and their median error.
    main: (usize, f64),
}

impl Calibration {
    fn of(&self, model: &str) -> f64 {
        self.models.get(model).copied().unwrap_or(self.ratio)
    }
}

struct Report {
    rows: Vec<Row>,
    parts: Vec<Part>,
    change: Change,
    calibration: Option<Calibration>,
    /// Real first calls of main sessions.
    first: Vec<f64>,
    sessions: usize,
    calls: u64,
    unreadable: usize,
    static_only: bool,
    titles: BTreeMap<String, String>,
}

/// What the first call was made of, for one kind of run, weighted by how many calls carried it.
struct Part {
    name: String,
    runs: usize,
    calls: f64,
    first: f64,
    kinds: Vec<(&'static str, f64)>,
    /// Share of the real first call the plan removes: at most, and without counting skill
    /// entries where the list was shortened to fit.
    most: f64,
    sure: f64,
    compactions: u64,
    again: f64,
}

fn parts(runs: &[Run], setup: &Setup, gone: &BTreeSet<Group>, ratio: &dyn Fn(&Run) -> f64) -> Vec<Part> {
    let mut groups: BTreeMap<String, Vec<&Run>> = BTreeMap::new();
    for run in runs.iter().filter(|r| r.kinds.contains_key("system prompt")) {
        let kind = match (run.main, run.calls >= 150) {
            (true, true) => format!("long main sessions, {}", run.host),
            (true, false) => format!("short main sessions, {}", run.host),
            (false, _) => format!("subagents, {}", run.host),
        };
        groups.entry(kind).or_default().push(run);
    }
    let mut out = Vec::new();
    for (name, runs) in groups {
        let calls: f64 = runs.iter().map(|r| r.calls as f64).sum();
        let mean = |f: &dyn Fn(&Run) -> f64| {
            runs.iter().map(|r| f(r) * r.calls as f64).sum::<f64>() / calls
        };
        let first = mean(&|r| r.first_input as f64);
        let mut kinds: BTreeMap<&'static str, f64> = BTreeMap::new();
        for run in &runs {
            for (kind, size) in &run.kinds {
                *kinds.entry(kind).or_default() += *size as f64 / ratio(run) * run.calls as f64 / calls;
            }
        }
        let mut kinds: Vec<_> = kinds.into_iter().collect();
        kinds.sort_by(|a, b| b.1.total_cmp(&a.1));
        let known: f64 = kinds.iter().map(|k| k.1).sum();
        kinds.push(("the request itself and unexplained", first - known));
        let removed = |run: &Run, all: bool| {
            let cut = !all && run.skills.values().any(|s| s.1);
            let skills = run.skills.iter().filter(|(n, _)| !cut && gone.contains(&skill_group(n, setup)));
            let rest = run.sources.iter().filter(|(n, _)| gone.contains(&source_group(n, setup)));
            let size = skills.map(|(_, s)| s.0).sum::<usize>() + rest.map(|(_, s)| s).sum::<usize>();
            size as f64 / ratio(run)
        };
        out.push(Part {
            name,
            runs: runs.len(),
            calls,
            first,
            kinds,
            most: mean(&|r| removed(r, true)) / first * 100.0,
            sure: mean(&|r| removed(r, false)) / first * 100.0,
            compactions: runs.iter().map(|r| r.compactions).sum(),
            again: runs.iter().map(|r| r.again as f64 / ratio(r)).sum(),
        });
    }
    out.sort_by(|a, b| (b.first * b.calls).total_cmp(&(a.first * a.calls)));
    out
}

fn median(list: &mut [f64]) -> f64 {
    list.sort_by(f64::total_cmp);
    match list.len() {
        0 => 0.0,
        n if n % 2 == 1 => list[n / 2],
        n => (list[n / 2 - 1] + list[n / 2]) / 2.0,
    }
}

/// Characters per token from real usage, checked on sessions left out of each fit.
fn calibrate(runs: &[Run]) -> Option<Calibration> {
    let points: Vec<(bool, f64, f64, &str)> = runs
        .iter()
        .filter_map(|r| Some((r.main, r.request? as f64, r.first_input as f64, r.model.as_str())))
        .collect();
    if points.len() < 3 {
        return None;
    }
    let mut errors = Vec::new();
    // Each model has its own tokenizer.
    let peers = |model: &str| points.iter().filter(|p| p.3 == model).count();
    for (i, (_, size, real, model)) in points.iter().enumerate() {
        let alone = peers(model) < 4;
        let mut others: Vec<f64> = points
            .iter()
            .enumerate()
            .filter(|(k, p)| *k != i && (alone || p.3 == *model))
            .map(|(_, p)| p.1 / p.2)
            .collect();
        errors.push(((size / median(&mut others)) - real).abs() / real * 100.0);
    }
    let mut own: Vec<f64> =
        points.iter().zip(&errors).filter(|(p, _)| p.0).map(|(_, e)| *e).collect();
    let main = (own.len(), median(&mut own));
    let middle = median(&mut errors);
    let mut ratios: Vec<f64> = points.iter().map(|p| p.1 / p.2).collect();
    let mut models = BTreeMap::new();
    for model in points.iter().map(|p| p.3).collect::<BTreeSet<_>>() {
        if peers(model) >= 4 {
            let mut own: Vec<f64> =
                points.iter().filter(|p| p.3 == model).map(|p| p.1 / p.2).collect();
            models.insert(model.to_owned(), median(&mut own));
        }
    }
    Some(Calibration {
        models,
        ratio: median(&mut ratios),
        sessions: points.len(),
        median: middle,
        p90: errors[(errors.len() * 9 / 10).min(errors.len() - 1)],
        worst: errors[errors.len() - 1],
        main,
    })
}

/// Sessions that used anything of this group, by any trace.
fn usage(group: &Group, scan: &Scan, setup: &Setup) -> Option<BTreeSet<String>> {
    let mut sessions = BTreeSet::new();
    let mut add = |test: &dyn Fn(&str, &str) -> bool| {
        for (key, who) in &scan.used {
            if let Some((kind, name)) = key.split_once(':')
                && test(kind, name)
            {
                sessions.extend(who.iter().cloned());
            }
        }
    };
    match group {
        Group::Plugin(plugin) => {
            let start = format!("{plugin}:");
            let server = format!("plugin_{}_", scan::server_key(plugin));
            let own = setup.plugins.iter().filter(|p| &p.name == plugin);
            let names: BTreeSet<&str> = own
                .flat_map(|p| p.skills.keys().chain(p.agents.keys()))
                .filter_map(|n| n.split_once(':').map(|(_, bare)| bare))
                // A bare name belongs to the personal skill of that name first.
                .filter(|bare| !setup.skills.contains_key(*bare))
                .collect();
            add(&|kind, name| match kind {
                "skill" | "agent" => name.starts_with(&start) || names.contains(name),
                "mcp" => name.starts_with(&server),
                _ => false,
            });
        }
        // A bundled skill can belong to the server of the same name.
        Group::Bundled(n) => add(&|kind, name| matches!(kind, "skill" | "mcp") && name == n),
        Group::Skill(n) | Group::ProjectSkill(n) => {
            add(&|kind, name| kind == "skill" && name == n);
        }
        Group::AccountSkills => add(&|kind, name| {
            kind == "skill"
                && (name.starts_with("anthropic-skills:")
                    || (setup.account_skills.contains_key(&format!("anthropic-skills:{name}"))
                        && !setup.skills.contains_key(name)))
        }),
        Group::Server(n) | Group::Notes(n) => add(&|kind, name| kind == "mcp" && name == n),
        Group::Agents => add(&|kind, name| kind == "agent" && !name.contains(':')),
        Group::Tool(n) => add(&|kind, name| kind == "tool" && name == n),
        Group::File(_) | Group::Fixed(_) => return None,
    }
    Some(sessions)
}

fn analyse(options: &Options) -> Report {
    let setup = setup::read(&options.home, &options.claude, &options.project);
    let scan = scan::scan(&options.claude, options.sessions, options.days);
    let calibration = calibrate(&scan.runs);
    let ratio = |run: &Run| calibration.as_ref().map_or(ROUGH, |c| c.of(&run.model));

    let mut total: BTreeMap<Group, f64> = BTreeMap::new();
    let mut carried: BTreeMap<Group, (f64, f64)> = BTreeMap::new();
    let mut seen: BTreeMap<Group, usize> = BTreeMap::new();
    let mut now: BTreeMap<Group, f64> = BTreeMap::new();
    let mut recent: BTreeMap<&str, usize> = BTreeMap::new();
    for run in &scan.runs {
        let ratio = ratio(run);
        let sizes = sizes(run, &setup);
        let known = recent.entry(run.host.as_str()).or_default();
        let current = run.main && run.has_listing && *known < RECENT;
        *known += usize::from(current);
        for (group, size) in sizes {
            *total.entry(group.clone()).or_default() += size as f64 / ratio * run.calls as f64;
            let sum = carried.entry(group.clone()).or_default();
            sum.0 += size as f64 / ratio * run.calls as f64;
            sum.1 += run.calls as f64;
            *seen.entry(group.clone()).or_default() += usize::from(run.main);
            if current {
                now.entry(group).or_insert(size as f64 / ratio);
            }
        }
    }
    let static_only = now.is_empty();
    if static_only {
        now = on_disk(&setup).into_iter().map(|(g, n)| (g, n as f64 / ROUGH)).collect();
    }

    let mut change = Change::default();
    let mut rows: Vec<Row> = now
        .into_iter()
        .map(|(group, size)| {
            let used = usage(&group, &scan, &setup).map(|s| s.len());
            let seen = seen.get(&group).copied().unwrap_or(0);
            let small = size < SMALL
                && carried.get(&group).is_none_or(|(sum, calls)| sum / calls < SMALL);
            let (remove, how) = verdict(&group, used, seen, small, &setup, &mut change);
            Row {
                tokens: size,
                total: total.get(&group).copied().unwrap_or(0.0),
                group,
                seen,
                used,
                remove,
                how,
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        b.remove.cmp(&a.remove).then(b.total.total_cmp(&a.total)).then(b.tokens.total_cmp(&a.tokens))
    });

    let gone: BTreeSet<Group> =
        rows.iter().filter(|r| r.remove).map(|r| r.group.clone()).collect();
    let parts = parts(&scan.runs, &setup, &gone, &ratio);
    Report {
        change,
        parts,
        rows,
        calibration,
        first: scan.runs.iter().filter(|r| r.main).map(|r| r.first_input as f64).collect(),
        sessions: scan.sessions,
        calls: scan.runs.iter().map(|r| r.calls).sum(),
        unreadable: scan.unreadable,
        static_only,
        titles: scan.titles,
    }
}

/// Without transcripts, only what the files say.
fn on_disk(setup: &Setup) -> BTreeMap<Group, usize> {
    let mut out = BTreeMap::new();
    for plugin in setup.plugins.iter().filter(|p| p.enabled) {
        let size = plugin.skills.values().chain(plugin.agents.values()).sum();
        out.insert(Group::Plugin(plugin.name.clone()), size);
    }
    for (name, size) in &setup.skills {
        out.insert(Group::Skill(name.clone()), *size);
    }
    for (name, size) in &setup.project_skills {
        out.insert(Group::ProjectSkill(name.clone()), *size);
    }
    if !setup.account_skills.is_empty() {
        out.insert(Group::AccountSkills, setup.account_skills.values().sum());
    }
    for (path, size) in &setup.files {
        out.insert(Group::File(path.display().to_string()), *size);
    }
    out
}

/// Whether the plan may turn it off, and the documented way or the reason not to.
fn verdict(
    group: &Group,
    used: Option<usize>,
    seen: usize,
    small: bool,
    setup: &Setup,
    change: &mut Change,
) -> (bool, String) {
    let keep = |why: &str| (false, why.to_owned());
    match group {
        Group::File(_) => return keep("written by you; never touched"),
        Group::Agents => return keep("part of Claude Code; left alone"),
        Group::Tool(n) if used == Some(0) && seen >= ENOUGH => {
            return (false, format!("never used; optional, by hand: `permissions.deny`: [\"{n}\"]"));
        }
        Group::Tool(_) => return keep("part of Claude Code; left alone"),
        Group::Fixed(n) if n == "session start hooks" => {
            return keep("a hook's use cannot be seen; edit `hooks` or its plugin yourself");
        }
        Group::Fixed(_) => return keep("part of Claude Code"),
        Group::Skill(n) | Group::Bundled(n) | Group::Server(n) | Group::Notes(n) | Group::Plugin(n)
            if n.starts_with("memorie") =>
        {
            return keep("Memorie itself");
        }
        _ => {}
    }
    if used.is_some_and(|n| n > 0) {
        return keep("used; kept");
    }
    // Claude Code's own counters reach further back than the transcripts.
    let counted = match group {
        Group::Skill(n) | Group::Bundled(n) | Group::ProjectSkill(n) => {
            setup.counted.contains(&format!("skill:{n}"))
        }
        Group::Plugin(n) => setup.counted.iter().any(|c| {
            c.starts_with(&format!("skill:{n}:")) || c.starts_with(&format!("plugin:{n}@"))
        }),
        _ => false,
    };
    if counted {
        return keep("Claude Code counted earlier use; kept");
    }
    if seen < ENOUGH {
        return (false, format!("offered in only {seen} sessions; too few to judge"));
    }
    match group {
        Group::Plugin(name) => {
            let mut copies = setup.plugins.iter().filter(|p| &p.name == name && p.enabled);
            match (copies.next(), copies.next()) {
                (Some(p), None) if p.silent => {
                    keep("never called, but it has hooks or other parts whose use cannot be seen")
                }
                (Some(p), None) => {
                    change.plugins.push(p.id.clone());
                    (true, format!("`enabledPlugins`: \"{}\": false", p.id))
                }
                (Some(_), Some(_)) => keep("installed twice; choose one in /plugin"),
                (None, _) => keep("not found enabled on disk; see /plugin"),
            }
        }
        Group::Skill(name) | Group::Bundled(name) => {
            if setup.overridden.contains(name) {
                return keep("already in your `skillOverrides`");
            }
            change.skills.push(name.clone());
            (true, "`skillOverrides`: \"user-invocable-only\" (you can still type it)".into())
        }
        Group::ProjectSkill(_) => keep("belongs to the project; decide it there with /skills"),
        Group::AccountSkills => keep("never used; turn them off in your claude.ai settings"),
        Group::Server(key) | Group::Notes(key) => match setup.servers.get(key) {
            Some(names) if names.len() == 1 => {
                let name = names.iter().next().cloned().unwrap_or_default();
                if setup.denied.contains(&name) {
                    return keep("already in your `deniedMcpServers`");
                }
                if !change.servers.contains(&name) {
                    change.servers.push(name.clone());
                }
                (true, format!("`deniedMcpServers`: {{\"serverName\": \"{name}\"}}"))
            }
            _ if matches!(group, Group::Notes(_)) => {
                keep("never used; stays while the app connects this server, see /mcp")
            }
            _ if setup.deny_rules.contains(&format!("mcp__{key}__*")) => {
                keep("already in your `permissions.deny`")
            }
            _ if key.starts_with("plugin_") => keep("its plugin is not enabled on disk now"),
            _ if small => keep("never used, but too small to matter"),
            _ => {
                change.tools.push(key.clone());
                (true, format!("`permissions.deny`: [\"mcp__{key}__*\"] (added by the app)"))
            }
        },
        _ => keep("left alone"),
    }
}

fn thousands(n: f64) -> String {
    let digits = format!("{:.0}", n.max(0.0));
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

impl Report {
    fn saving(&self) -> String {
        let removed = self.rows.iter().filter(|r| r.remove).map(|r| r.total).sum::<f64>();
        let mut out = format!(
            "Estimated: these took {} tokens over the calls analysed, mostly cache reads, which \
             cost a tenth of fresh input.",
            thousands(removed)
        );
        let carried: f64 = self.parts.iter().map(|p| p.first * p.calls).sum();
        if carried > 0.0 {
            let share = |f: &dyn Fn(&Part) -> f64| {
                self.parts.iter().map(|p| f(p) * p.first * p.calls).sum::<f64>() / carried
            };
            let _ = write!(
                out,
                " That is {:.1}% to {:.1}% of the real first call. The lower figure leaves out \
                 skill entries wherever Claude Code had shortened the list to fit, because the \
                 kept descriptions may grow back into that space.",
                share(&|p| p.sure),
                share(&|p| p.most)
            );
        }
        out
    }

    fn render(&self) -> String {
        let mut out = String::from("# Fixed prefix of your sessions\n\n");
        let mut first = self.first.clone();
        let _ = writeln!(
            out,
            "Measured: {} sessions, {} model calls with their subagents; first call {} tokens \
             (median), {} (largest).",
            self.sessions,
            thousands(self.calls as f64),
            thousands(median(&mut first)),
            thousands(first.last().copied().unwrap_or(0.0))
        );
        match &self.calibration {
            Some(c) => {
                let _ = writeln!(
                    out,
                    "Estimated: tokens per source, at {:.2} characters per token \
                     (median; each model has its own). Checked against \
                     the real first call of {} recorded requests, each left out of its own fit: \
                     error {:.1}% (median), {:.1}% (9 of 10), {:.1}% (worst); \
                     main sessions alone ({}): {:.1}% (median).",
                    c.ratio, c.sessions, c.median, c.p90, c.worst, c.main.0, c.main.1
                );
            }
            None => {
                let _ = writeln!(
                    out,
                    "Estimated: tokens per source at a rough {ROUGH} characters per token; too few \
                     recorded requests to check it."
                );
            }
        }
        if self.static_only {
            out.push_str(
                "No recent transcript lists what was sent, so sizes come from files on disk and \
                 MCP servers and hooks are missing.\n",
            );
        }
        if self.unreadable > 0 {
            let _ = writeln!(out, "{} transcripts could not be read in full.", self.unreadable);
        }
        for part in &self.parts {
            let _ = writeln!(
                out,
                "\n## {}: {} runs, {} calls\nReal first call {} tokens, weighted by calls. The plan \
                 removes {:.1}% to {:.1}% of it. Listings sent again later: {} tokens, with {} \
                 compactions.",
                part.name,
                part.runs,
                thousands(part.calls),
                thousands(part.first),
                part.sure,
                part.most,
                thousands(part.again),
                part.compactions
            );
            for (kind, tokens) in &part.kinds {
                let _ = writeln!(out, "- {kind}: {tokens:.0} ({:.1}%)", tokens / part.first * 100.0);
            }
        }
        out.push_str(
            "\n| source | tokens per call | offered in | used in | tokens over real calls | how |\n\
             |---|--:|--:|--:|--:|---|\n",
        );
        for row in &self.rows {
            let used = row.used.map_or("unknown".into(), |n| n.to_string());
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} | {} | {}{} |",
                match &row.group {
                    Group::Server(n) | Group::Notes(n) if self.titles.contains_key(n) => {
                        format!("{} ({})", row.group.label(), self.titles[n])
                    }
                    group => group.label(),
                },
                thousands(row.tokens),
                row.seen,
                used,
                thousands(row.total),
                if row.remove { "turn off: " } else { "" },
                row.how
            );
        }
        let count = self.rows.iter().filter(|r| r.remove).count();
        if count == 0 {
            out.push_str("\nNothing can be turned off safely.\n");
        } else {
            let _ = writeln!(out, "\n{count} sources were never used and can be turned off.");
            out.push_str(&self.saving());
            out.push_str("\nSee the exact change with `memorie prefix --plan`.\n");
        }
        out
    }
}

#[cfg(test)]
mod tests;
