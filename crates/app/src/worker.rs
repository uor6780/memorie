//! Everything slow happens here, away from the window's thread.

use crate::clipboard;
use anyhow::{Context, Result, bail, ensure};
use app::command::{known, registered};
use notify::{RecursiveMode, Watcher as _};
use std::{
    collections::{HashMap, HashSet},
    env, fs,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock, PoisonError,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};
use store::{
    Store,
    registry::{self, Project},
};

const POLL: Duration = Duration::from_secs(1);
/// With the window away, only agents that use files still need an answer.
const HIDDEN_POLL: Duration = Duration::from_secs(5);
/// Sizes change outside the memory, and the ages shown on screen grow old.
const FULL_REFRESH: Duration = Duration::from_secs(30);
/// How often to look for agents that were installed or connected outside the app.
const AGENTS_POLL: Duration = Duration::from_secs(3);
/// How often a memory that could not be opened is tried again.
const RETRY: Duration = Duration::from_secs(10);
const FIRST_SCAN: Duration = Duration::from_secs(5);
/// Before starting again after a fault.
const REST: Duration = Duration::from_secs(2);
/// Problems the page already shows or showed.
static TOLD: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub enum Job {
    Ready,
    Visible(bool),
    /// The card that connects an agent came on screen or left it.
    Connecting(bool),
    /// The short command is ready to be shown.
    Linked,
    Refresh,
    /// An agent, and whether it is set up by hand.
    Copy(String, bool),
    /// The person asked for these agents to be set up.
    Connect(Vec<String>),
    /// Files changed in a watched project, or the list of projects changed.
    Files,
    /// The watcher of a project, or nothing when it could not start.
    Watching(String, Option<watch::Watcher>),
    Forget(String),
    NoticeSeen(String, i64),
    NoteStatus(String, i64, String),
}

/// `run` sends a script to the page.
pub fn start(run: impl Fn(String) + Send + Clone + 'static) -> Sender<Job> {
    let (jobs, inbox) = channel();
    let own = jobs.clone();
    thread::spawn(move || {
        let mut page = Page { ready: false, visible: true, connecting: false };
        let mut told = false;
        // Without this one fault would leave the page still, with old data, until the app is opened again.
        while catch_unwind(AssertUnwindSafe(|| work(&inbox, &own, &run, &mut page))).is_err() {
            if !std::mem::replace(&mut told, true) {
                run(message("Something failed while reading your projects. Memorie is trying again"));
            }
            thread::sleep(REST);
            let _ = own.send(Job::Refresh);
        }
    });
    jobs
}

/// What the page last said about itself.
struct Page {
    ready: bool,
    visible: bool,
    connecting: bool,
}

/// Does the jobs in the order they were asked for, so that what was copied last is what stays copied.
fn hands(
    jobs: &Sender<Job>,
    run: &(impl Fn(String) + Send + Clone + 'static),
    perform: impl Fn(Job) -> Result<()> + Send + 'static,
) -> Sender<Job> {
    let (asked, todo) = channel();
    let (jobs, run) = (jobs.clone(), run.clone());
    thread::spawn(move || {
        for job in todo {
            match catch_unwind(AssertUnwindSafe(|| perform(job))) {
                Ok(Ok(())) => {}
                Ok(Err(error)) => run(message(&format!("{error:#}"))),
                Err(_) => run(message("That failed. Try it again")),
            }
            let _ = jobs.send(Job::Refresh);
        }
    });
    asked
}

fn work(
    inbox: &Receiver<Job>,
    jobs: &Sender<Job>,
    run: &(impl Fn(String) + Send + Clone + 'static),
    page: &mut Page,
) {
    // Copying never waits for a slower job.
    let [copies, changes] = [(); 2].map(|()| {
        let page = run.clone();
        hands(jobs, run, move |job| perform(job, &page))
    });
    let started_as = command_line().ok().and_then(|exe| stamp(&exe));
    let mut told = false;
    let mut missed = false;
    let mut watch = Watch::default();
    let mut live = Live::default();
    let mut refreshed = Instant::now();
    let mut measured = app::measured();
    let mut listed: Option<HashSet<String>> = None;
    let mut card = Card { on: page.connecting, ..Card::default() };
    match launcher() {
        // Asking the shell for its folders can take a moment.
        Ok(launcher) => {
            let jobs = jobs.clone();
            thread::spawn(move || {
                if let Err(error) = agent::link_command(&launcher) {
                    eprintln!("cannot link the memorie command: {error:#}");
                }
                let _ = jobs.send(Job::Linked);
                for change in agent::repair() {
                    eprintln!("{change}");
                }
            });
        }
        Err(error) => eprintln!("cannot prepare the memorie command: {error:#}"),
    }
    let _registry = store::data_dir()
        .and_then(|dir| watch_registry(&dir, jobs.clone()))
        .inspect_err(|error| eprintln!("cannot watch the project list: {error:#}"));
    loop {
        let poll = match (page.ready, page.visible) {
            (true, true) => Some(POLL),
            (true, false) if watch.uses_files() => Some(HIDDEN_POLL),
            _ => None,
        };
        let job = if let Some(poll) = poll {
            match inbox.recv_timeout(poll) {
                Ok(job) => Some(job),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match inbox.recv() {
                Ok(job) => Some(job),
                Err(_) => return,
            }
        };
        let mut force = false;
        match job {
            None => {
                force = refreshed.elapsed() >= FULL_REFRESH || app::measured() != measured;
                if force && page.visible && !told && is_replaced(started_as.as_ref()) {
                    told = true;
                    run(UPDATED.into());
                }
            }
            Some(Job::Refresh) => force = true,
            Some(Job::Ready) => {
                page.ready = true;
                told = false;
                TOLD.lock().unwrap_or_else(PoisonError::into_inner).clear();
                if let Some(text) = old_copy() {
                    run(message(&text));
                }
                live.shown.clear();
                watch.changed();
                listed = None;
                live.follow(&watch.projects, jobs);
            }
            Some(Job::Visible(now)) => {
                force = now && !page.visible;
                page.visible = now;
                if force && !told && is_replaced(started_as.as_ref()) {
                    told = true;
                    run(UPDATED.into());
                }
            }
            Some(Job::Connecting(on)) => {
                page.connecting = on;
                card = Card { on, ..Card::default() };
            }
            Some(Job::Linked) => card.installed = None,
            Some(Job::Files) => {}
            Some(Job::Watching(id, watcher)) => {
                // One look for all of them: each one makes the page read every project again.
                force = live.started(id, watcher);
            }
            // Nothing here may keep the memory open while it is deleted.
            Some(Job::Forget(id)) => {
                live.drop(&id);
                watch.stores.remove(&id);
                run(message(&match app::forget(&id) {
                    Ok(name) => format!("{name} is forgotten"),
                    Err(error) => format!("{error:#}"),
                }));
                force = true;
            }
            Some(other) => {
                let is_copy = matches!(other, Job::Copy(..));
                let _ = if is_copy { &copies } else { &changes }.send(other);
                continue;
            }
        }
        if !page.ready {
            continue;
        }
        force |= watch.read_inboxes();
        if !page.visible {
            missed |= force;
            if watch.changed() {
                missed = true;
                watch.publish();
            }
            continue;
        }
        if card.changed() {
            run(connect());
        }
        force |= std::mem::take(&mut missed);
        let changed = watch.changed();
        if changed || force {
            watch.publish();
            refreshed = Instant::now();
            measured = app::measured();
            live.follow(&watch.projects, jobs);
            run(update());
            let ids: HashSet<_> = watch.projects.iter().map(|project| project.id.clone()).collect();
            // The page already loaded with the first ones.
            if let Some(before) = &listed {
                for project in watch.projects.iter().filter(|project| !before.contains(&project.id)) {
                    run(opened(&project.id));
                }
            }
            listed = Some(ids);
            for script in live.notices(&watch) {
                run(script);
            }
        }
    }
}

fn perform(job: Job, run: &impl Fn(String)) -> Result<()> {
    match job {
        Job::Connect(agents) => {
            let answers = join(&agents);
            // The page learns what is really installed before it says so.
            run(connect());
            run(format!("window.memorieConnected?.({});", app::script(&answers)));
        }
        Job::Copy(agent, manual) => {
            let copied = launcher().and_then(|launcher| {
                clipboard::copy(&app::connect_text(&launcher, &agent, manual).context("There is nothing to copy")?)
            });
            let mode = if manual { "manual" } else { "auto" };
            run(format!("window.memorieCopied?.({}, '{mode}', {});", app::script(&agent), copied.is_ok()));
            copied?;
        }
        Job::NoticeSeen(id, notice) => {
            Store::open(&registered(&id)?.root)?.notice_seen(notice)?;
        }
        Job::NoteStatus(id, note, status) => {
            let store = Store::open(&known(&id)?.root)?;
            ensure!(store.note_set_status(note, &status)?, "that note is no longer here");
        }
        Job::Ready
        | Job::Visible(_)
        | Job::Connecting(_)
        | Job::Linked
        | Job::Refresh
        | Job::Files
        | Job::Watching(..)
        | Job::Forget(_) => {}
    }
    Ok(())
}

/// Registers and scans the project that contains `folder`. The watcher finishes a large one.
pub fn open(folder: &Path) -> Result<(Project, Store)> {
    ensure!(folder.is_dir(), "That is a file. Choose the folder it is in.");
    let root = store::find_root(folder);
    let home = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .and_then(|home| fs::canonicalize(home).ok());
    if root.parent().is_none() || home.is_some_and(|home| home.starts_with(&root)) {
        bail!("Choose the folder of one project");
    }
    let store = Store::open(&root)?;
    index::sync(&store, FIRST_SCAN)?;
    Ok((registry::touch(&root)?, store))
}

/// Watches which agents have Memorie. The page asks for it as soon as it opens, so this runs whenever
/// the window can be seen; each look reads the settings of every agent, so it rests in between.
#[derive(Default)]
struct Card {
    on: bool,
    looked: Option<Instant>,
    /// Nothing until the page has the current answer.
    installed: Option<Vec<&'static str>>,
}

impl Card {
    fn changed(&mut self) -> bool {
        if !self.is_due(Instant::now()) {
            return false;
        }
        let ids = agent::clients().into_iter().map(|client| client.id);
        self.is_new(ids.filter(|id| agent::installed(id)).collect())
    }

    /// At once when the page has no answer yet, else after a rest.
    fn is_due(&mut self, now: Instant) -> bool {
        let rested = self.looked.is_none_or(|looked| now.duration_since(looked) >= AGENTS_POLL);
        let due = self.on && (self.installed.is_none() || rested);
        if due {
            self.looked = Some(now);
        }
        due
    }

    fn is_new(&mut self, now: Vec<&'static str>) -> bool {
        let now = Some(now);
        let changed = now != self.installed;
        self.installed = now;
        changed
    }
}

/// Keeps every project whose folder is there up to date while the app is open.
#[derive(Default)]
struct Live {
    watchers: HashMap<String, watch::Watcher>,
    starting: HashSet<String>,
    shown: HashSet<(String, i64, String)>,
}

impl Live {
    /// Starts watching new projects, and tries again the ones that could not be watched.
    fn follow(&mut self, projects: &[Project], jobs: &Sender<Job>) {
        let there = |id: &str| projects.iter().any(|p| p.id == id && p.root.is_dir());
        self.watchers.retain(|id, _| there(id));
        self.starting.retain(|id| there(id));
        let new: Vec<_> = projects
            .iter()
            .filter(|p| there(&p.id) && !self.watchers.contains_key(&p.id))
            .filter(|p| self.starting.insert(p.id.clone()))
            .cloned()
            .collect();
        if new.is_empty() {
            return;
        }
        let jobs = jobs.clone();
        thread::spawn(move || {
            for project in new {
                let changes = jobs.clone();
                let watcher = watch::start(&project.root, move |_| {
                    let _ = changes.send(Job::Files);
                })
                .inspect_err(|error| eprintln!("cannot watch a project: {error:#}"))
                .ok();
                let _ = jobs.send(Job::Watching(project.id, watcher));
            }
        });
    }

    /// True when it was the last one being started.
    fn started(&mut self, id: String, watcher: Option<watch::Watcher>) -> bool {
        // Forgotten or gone in the meantime when it is no longer in the list.
        if self.starting.remove(&id)
            && let Some(watcher) = watcher
        {
            self.watchers.insert(id, watcher);
        }
        self.starting.is_empty()
    }

    fn drop(&mut self, id: &str) {
        self.watchers.remove(id);
        self.starting.remove(id);
    }

    /// What the page has not shown yet, and notices that grew since then.
    fn notices(&mut self, watch: &Watch) -> Vec<String> {
        let mut scripts = Vec::new();
        for project in &watch.projects {
            let Some((store, _)) = watch.stores.get(&project.id) else { continue };
            for notice in store.notices_pending().unwrap_or_default() {
                if self.shown.insert((project.id.clone(), notice.id, notice.text())) {
                    scripts.push(app::notice(project, &notice));
                }
            }
        }
        scripts
    }
}

/// The path agents are given. It stays the same when the app moves or is updated.
fn launcher() -> Result<PathBuf> {
    static READY: OnceLock<PathBuf> = OnceLock::new();
    // The app may have been replaced since it started, by one the person has not allowed yet.
    if let Some(ready) = READY.get().filter(|ready| agent::is_copy(ready)) {
        return Ok(ready.clone());
    }
    let launcher = agent::install_launcher(&command_line()?)?;
    Ok(READY.get_or_init(|| launcher).clone())
}

/// The page offers to restart. It never happens by itself.
const UPDATED: &str = "window.memorieUpdated?.();";

fn old_copy() -> Option<String> {
    let (theirs, own) = (agent::kept_newer()?, env!("CARGO_PKG_VERSION"));
    Some(format!("This is an older copy, Memorie {own}. Your agents use {theirs}. Open the newer one"))
}

/// Tells one build of a file from another that took its place.
fn stamp(exe: &Path) -> Option<(u64, SystemTime)> {
    let found = fs::metadata(exe).ok()?;
    Some((found.len(), found.modified().ok()?))
}

/// Whether the app on disk is no longer the one that is running.
fn is_replaced(started_as: Option<&(u64, SystemTime)>) -> bool {
    let now = command_line().ok().and_then(|exe| stamp(&exe));
    matches!((started_as, now), (Some(before), Some(now)) if *before != now)
}

/// Asks for a look as soon as any process changes the list of projects.
fn watch_registry(dir: &Path, jobs: Sender<Job>) -> Result<notify::RecommendedWatcher> {
    store::private_dir(dir)?;
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let ours = |path: &PathBuf| path.file_name().is_some_and(|name| name == "registry.json");
        if event.map_or(true, |event| event.need_rescan() || event.paths.iter().any(ours)) {
            let _ = jobs.send(Job::Files);
        }
    })?;
    watcher.watch(dir, RecursiveMode::NonRecursive)?;
    Ok(watcher)
}

/// The command agents call, installed next to the app.
pub fn command_line() -> Result<PathBuf> {
    let app = env::current_exe()?;
    agent::check_place(&app)?;
    let exe = app.with_file_name(format!("memorie{}", env::consts::EXE_SUFFIX));
    ensure!(exe.is_file(), "The memorie command is missing next to the app");
    Ok(exe)
}

pub fn update() -> String {
    match registry::list() {
        Ok(projects) => {
            let (projects, problems) = app::read(&projects);
            format!("window.memorieUpdate?.({projects});{}", unsaid(problems))
        }
        Err(error) => unsaid(vec![format!("{error:#}")]),
    }
}

/// Shows the problems that are new since the last look, each once. One that is solved can be told again.
fn unsaid(problems: Vec<String>) -> String {
    let mut told = TOLD.lock().unwrap_or_else(PoisonError::into_inner);
    let new: Vec<_> = problems.iter().filter(|problem| !told.contains(problem)).cloned().collect();
    *told = problems;
    if new.is_empty() { String::new() } else { message(&new.join(". ")) }
}

/// Sets up these agents, and how each one went: ready, half done, or why not.
fn join(agents: &[String]) -> Vec<serde_json::Value> {
    // The first one brings the other along. The button named every one of these, so any still left out is asked for by name.
    let mut first = agents.first().map(|agent| {
        launcher().and_then(|launcher| agent::set_up(agent, &launcher, &agent::Savings::default())).map(|done| done.lines)
    });
    let answer = |agent: &String| {
        let done = match first.take() {
            Some(done) => done,
            None if agent::installed(agent) => Ok(Vec::new()),
            None => launcher().and_then(|launcher| agent::install(agent, &launcher)).map(|done| done.notes),
        };
        let ready = done.is_ok() && agent::installed(agent);
        if let Ok(lines) = &done
            && !ready
        {
            eprintln!("{agent} is only half connected: {}", lines.join(" "));
        }
        let why = done.as_ref().err().map(|error| format!("{error:#}")).unwrap_or_default();
        serde_json::json!({"id": agent, "ready": ready, "started": done.is_ok(), "why": app::homely(&why)})
    };
    agents.iter().map(answer).collect()
}

fn connect() -> String {
    format!("window.memorieConnect?.({});", app::script(&app::connect_data()))
}

pub fn opened(id: &str) -> String {
    format!("window.memorieOpened?.({});", app::script(id))
}

pub fn message(text: &str) -> String {
    format!("window.memorieMessage?.({});", app::script(text))
}

/// Notices changes made by any process without reading the memories.
#[derive(Default)]
struct Watch {
    registry: Option<SystemTime>,
    projects: Vec<Project>,
    there: Vec<bool>,
    stores: HashMap<String, (Store, i64)>,
    /// When the memories that could not be opened were last tried.
    tried: Option<Instant>,
}

impl Watch {
    fn changed(&mut self) -> bool {
        let modified = store::data_dir()
            .and_then(|dir| Ok(fs::metadata(dir.join("registry.json"))?.modified()?))
            .ok();
        let mut changed = modified != self.registry;
        if changed {
            self.registry = modified;
            // A list that cannot be read now says nothing about the projects, so they stay.
            match registry::list() {
                Ok(projects) => self.projects = projects,
                Err(error) => eprintln!("cannot read the project list: {error:#}"),
            }
            self.stores.retain(|id, _| self.projects.iter().any(|project| project.id == *id));
        }
        let there: Vec<_> = self.projects.iter().map(|project| project.root.is_dir()).collect();
        changed |= there != self.there;
        // Another folder at the same path may be another project, with another memory.
        let open = self.stores.len();
        self.stores.retain(|_, (store, _)| !store.is_replaced());
        changed |= self.stores.len() != open;
        // Another process may only keep a memory busy for a while.
        if changed || self.tried.is_some_and(|tried| tried.elapsed() >= RETRY) {
            self.there = there;
            self.tried = None;
            for (project, there) in self.projects.iter().zip(&self.there) {
                if *there && !self.stores.contains_key(&project.id) {
                    match Store::open(&project.root) {
                        Ok(store) => {
                            if let Err(error) = digest::repair(&store) {
                                eprintln!("cannot repair the errors of {}: {error:#}", project.name);
                            }
                            self.stores.insert(project.id.clone(), (store, 0));
                        }
                        Err(_) => self.tried = Some(Instant::now()),
                    }
                }
            }
        }
        for (store, seen) in self.stores.values_mut() {
            let version = version(store).unwrap_or(*seen);
            changed |= version != *seen;
            *seen = version;
        }
        changed
    }

    fn with_files(&self) -> impl Iterator<Item = &Store> {
        self.stores
            .values()
            .map(|(store, _)| store)
            .filter(|store| atlas::files_allowed(store))
    }

    fn uses_files(&self) -> bool {
        self.with_files().next().is_some()
    }

    /// Saves what agents without tools left in their folder. True when there was something new.
    fn read_inboxes(&self) -> bool {
        self.with_files().fold(false, |saved, store| match atlas::ingest(store) {
            Ok(report) => saved || report.saved > 0 || !report.problems.is_empty(),
            Err(error) => {
                eprintln!("cannot read what an agent left: {error:#}");
                saved
            }
        })
    }

    fn publish(&self) {
        for store in self.with_files() {
            if let Err(error) = atlas::publish(store) {
                eprintln!("cannot refresh the map for agents: {error:#}");
            }
        }
    }
}

fn version(store: &Store) -> Result<i64> {
    store
        .conn
        .query_row("PRAGMA data_version", [], |row| row.get(0))
        .context("cannot watch the memory")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_hears_about_each_change_once() {
        let mut card = Card::default();
        assert!(!card.changed());
        card.on = true;
        assert!(card.is_new(vec![]) && !card.is_new(vec![]));
        assert!(card.is_new(vec!["claude"]) && !card.is_new(vec!["claude"]));
        assert!(connect().starts_with("window.memorieConnect?.({\"agents\":["));
    }

    const ROLE: &str = "MEMORIE_TEST_ROLE";

    /// A copy of these tests with a home of its own, next to a stand-in for the command.
    #[cfg(target_os = "macos")]
    #[test]
    fn other_processes_are_seen_and_claude_is_connected() {
        let own = env::current_exe().unwrap();
        let dir = tempfile::tempdir_in(own.parent().unwrap()).unwrap();
        let (app, home) = (dir.path().join("memorie-app"), dir.path().join("home"));
        fs::copy(&own, &app).unwrap();
        fs::copy("/usr/bin/true", dir.path().join("memorie")).unwrap();
        fs::create_dir_all(home.join("Library/Application Support/Claude")).unwrap();
        let output = std::process::Command::new(&app)
            .args(["--exact", "worker::tests::plays_a_role", "--ignored", "--nocapture"])
            .env(ROLE, "app")
            .env("HOME", &home)
            .env("MEMORIE_HOME", home.join("memory"))
            .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stdout);
        println!("{said}");
        assert!(output.status.success(), "{said}{}", String::from_utf8_lossy(&output.stderr));
    }

    #[test]
    #[ignore = "run by other_processes_are_seen_and_claude_is_connected"]
    fn plays_a_role() {
        let root = env::home_dir().unwrap().join("cinema");
        match env::var(ROLE).as_deref() {
            Ok("agent") => {
                // Its own project, though these tests run inside the folder of another.
                fs::create_dir_all(root.join(".git")).unwrap();
                fs::write(root.join("MEMORIE.md"), "# cinema\n\n## About\nSells tickets.\n").unwrap();
                open(&root).unwrap();
            }
            Ok("app") => watches_and_connects(&root),
            _ => {}
        }
    }

    fn watches_and_connects(root: &Path) {
        let ((jobs, inbox), (say, said)) = (channel(), channel());
        let sender = jobs.clone();
        thread::spawn(move || {
            let mut page = Page { ready: false, visible: true, connecting: false };
            work(&inbox, &sender, &move |script| drop(say.send(script)), &mut page);
        });
        let until = |what: &str, text: &str| {
            let start = Instant::now();
            loop {
                let left = Duration::from_secs(20).saturating_sub(start.elapsed());
                let script: String = said.recv_timeout(left).unwrap_or_else(|_| panic!("{what}: never"));
                if script.contains(text) {
                    println!("{what}: {} ms", start.elapsed().as_millis());
                    assert!(start.elapsed() < Duration::from_secs(5), "{what} is slow");
                    return script;
                }
            }
        };
        jobs.send(Job::Ready).unwrap();
        // Without projects there is nothing to tell the page yet.
        thread::sleep(Duration::from_millis(1500));
        let done = std::process::Command::new(env::current_exe().unwrap())
            .args(["--exact", "worker::tests::plays_a_role", "--ignored"])
            .env(ROLE, "agent")
            .status();
        assert!(done.unwrap().success());
        let script = until("a new project is shown", "\"name\":\"cinema\"");
        if !script.contains("About%0ASells tickets.") {
            until("its MEMORIE.md is shown", "About%0ASells tickets.");
        }
        thread::sleep(Duration::from_millis(1500));
        fs::write(root.join("shop.ts"), "export const shop = 1;\n").unwrap();
        until("a new file is shown", "shop.ts|");

        jobs.send(Job::Connect(vec!["claude".into(), "claude-desktop".into()])).unwrap();
        let answer = until("Claude is connected", "memorieConnected");
        println!("{answer}");
        let home = env::home_dir().unwrap();
        let settings = fs::read_to_string(home.join("Library/Application Support/Claude/claude_desktop_config.json"));
        assert!(settings.unwrap().contains("memorie") && agent::installed("claude-desktop"));
        assert!(answer.contains(r#"{"id":"claude-desktop","ready":true,"started":true,"why":""}"#), "{answer}");
        assert!(answer.contains(&format!(r#"{{"id":"claude","ready":{}"#, agent::installed("claude"))), "{answer}");
        assert!(home.join(".claude/settings.json").is_file());
    }

    #[test]
    fn many_projects_starting_ask_for_one_look() {
        let mut live = Live::default();
        live.starting.extend(["a", "b", "c"].map(String::from));
        let looks: Vec<_> = ["a", "b", "c"].map(|id| live.started(id.into(), None)).into();
        assert_eq!(looks, [false, false, true]);
    }

    #[test]
    fn a_replaced_program_is_noticed() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("memorie");
        fs::write(&exe, "one").unwrap();
        let before = stamp(&exe);
        assert!(before.is_some() && before == stamp(&exe));
        fs::write(dir.path().join("new"), "three").unwrap();
        fs::rename(dir.path().join("new"), &exe).unwrap();
        assert!(stamp(&exe).is_some() && stamp(&exe) != before);
    }

    #[test]
    fn a_problem_is_told_once_until_it_is_solved() {
        let busy = || vec!["Cannot read the memory of shop: busy".to_owned()];
        assert!(unsaid(busy()).contains("shop") && unsaid(busy()).is_empty());
        assert!(unsaid(Vec::new()).is_empty());
        assert!(unsaid(busy()).contains("shop"));
    }

    #[test]
    fn jobs_are_done_in_order_and_a_failed_one_does_not_stop_the_rest() {
        let ((jobs, inbox), (say, said)) = (channel(), channel());
        let (did, done) = channel();
        let asked = hands(&jobs, &move |script| say.send(script).unwrap(), move |job| {
            let Job::Forget(id) = job else { unreachable!() };
            did.send(id.clone()).unwrap();
            ensure!(id != "wrong", "it went wrong");
            assert!(id != "broken", "broken (expected)");
            Ok(())
        });
        let ids = ["one", "wrong", "broken", "two"];
        for id in ids {
            asked.send(Job::Forget(id.into())).unwrap();
        }
        for id in ids {
            assert!(matches!(inbox.recv_timeout(Duration::from_secs(10)), Ok(Job::Refresh)));
            assert_eq!(done.recv().unwrap(), id);
        }
        assert!(said.recv().unwrap().contains("it went wrong"));
        assert!(said.recv().unwrap().contains("That failed") && said.try_recv().is_err());
    }

    #[test]
    fn the_card_rests_between_looks() {
        let mut card = Card { on: true, ..Card::default() };
        let start = Instant::now();
        assert!(card.is_due(start));
        card.is_new(vec![]);
        assert!(!card.is_due(start + Duration::from_secs(1)));
        assert!(!card.is_due(start + Duration::from_secs(2)));
        assert!(card.is_due(start + AGENTS_POLL));
        assert!(!card.is_due(start + AGENTS_POLL + Duration::from_secs(1)));
        card.installed = None;
        assert!(card.is_due(start + AGENTS_POLL + Duration::from_secs(1)));
        card.on = false;
        assert!(!card.is_due(start + AGENTS_POLL * 9));
    }

    #[test]
    fn refuses_files_and_whole_disks() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("notes.txt");
        fs::write(&file, "text").unwrap();
        assert!(open(&file).is_err());
        assert!(open(Path::new("/")).is_err());
    }

    #[test]
    fn a_project_added_by_another_process_is_noticed_without_polling() {
        let dir = tempfile::tempdir().unwrap();
        let (jobs, inbox) = channel();
        let _watcher = watch_registry(dir.path(), jobs).unwrap();
        fs::write(dir.path().join("registry.json.tmp"), "[]").unwrap();
        fs::rename(dir.path().join("registry.json.tmp"), dir.path().join("registry.json")).unwrap();
        assert!(matches!(inbox.recv_timeout(Duration::from_secs(10)), Ok(Job::Files)));
    }

    #[test]
    fn agents_with_only_files_are_read_and_answered() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.ts"), "export const a = 1").unwrap();
        let store = Store::open_at(&dir.path().join("memory.db"), dir.path()).unwrap();
        index::sync(&store, FIRST_SCAN).unwrap();
        let mut watch = Watch::default();
        let bridge = dir.path().join(".memorie");
        watch.stores.insert("p".into(), (store, 0));
        assert!(!watch.uses_files() && !watch.read_inboxes());

        fs::create_dir_all(bridge.join("inbox")).unwrap();
        atlas::allow_files(&watch.stores["p"].0, true).unwrap();
        let batch = r#"{"files": [{"path": "a.ts", "purpose": "Holds the first constant"}]}"#;
        fs::write(bridge.join("inbox/myagent-1.json"), batch).unwrap();
        assert!(watch.uses_files() && watch.read_inboxes());
        assert!(!watch.read_inboxes());
        watch.publish();
        assert!(fs::read_to_string(bridge.join("MAP.md")).unwrap().contains("Holds the first constant"));
        let purpose = watch.stores["p"].0.purpose("file:a.ts").unwrap().unwrap();
        assert_eq!(purpose.author, "myagent");
    }

    #[test]
    fn notices_changes_from_other_connections_once() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("memory.db");
        let watched = Store::open_at(&db, dir.path()).unwrap();
        let writer = Store::open_at(&db, dir.path()).unwrap();
        let before = version(&watched).unwrap();
        assert_eq!(version(&watched).unwrap(), before);
        writer.touch_session("s", "claude").unwrap();
        let after = version(&watched).unwrap();
        assert_ne!(after, before);
        assert_eq!(version(&watched).unwrap(), after);
    }
}
