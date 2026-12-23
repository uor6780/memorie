//! `--check`: opens the real page in a window nobody sees, with a project or on Welcome, and reports whether the page works.
//! With `--wait-join` it also waits until an agent joins from outside and the page shows its project,
//! and with `--wait-described` until the page has descriptions of at least half of its files, as agents may skip obvious ones.
//! With `--tour` it opens several projects, walks the interface (`tour.js`) and saves what WebKit drew in
//! `tour` inside the memory folder. No check shows its window: `unseen.js` stands in for the missing screen.

use crate::{UserEvent, worker};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
use store::{NewError, registry::Project};
use tao::event_loop::EventLoopProxy;

pub const LIMIT: Duration = Duration::from_secs(20);
/// Time for the map to be drawn, and for late errors to show up.
pub const SETTLE: Duration = Duration::from_secs(2);

/// How often the page is asked while an agent is awaited.
pub const AGAIN: Duration = Duration::from_millis(250);

pub const WATCH: &str = "(() => { \
    const post = text => window.ipc.postMessage(JSON.stringify({cmd: 'page_error', text: String(text).slice(0, 500)})); \
    addEventListener('error', e => post(e.message ? `${e.message} (${(e.filename || '').split('/').pop()}:${e.lineno})` : `Cannot load ${e.target?.src || e.target?.href}`), true); \
    addEventListener('unhandledrejection', e => post(e.reason?.message || e.reason)); \
    addEventListener('securitypolicyviolation', e => post(`Blocked by the policy: ${e.violatedDirective} ${e.blockedURI}`)); \
    })();";

/// What every check needs in a page that is not on screen.
pub const UNSEEN: &str = include_str!("unseen.js");
/// The walk of `--tour`, which must be there before the page.
pub const TOUR: &str = include_str!("tour.js");
const FRAME: Duration = Duration::from_millis(16);
const TOUR_LIMIT: Duration = Duration::from_secs(120);

/// What a page without a chosen project shows.
const WELCOME: &str = "(() => { \
    const seen = e => !!e && e.checkVisibility(), all = window.MEMORIE || [], first = all[0]; \
    const start = document.querySelector('#start'), name = first?.name || null; \
    const lines = (first?.raw || '').split('\\n').filter(Boolean).length; \
    const paths = (first?.raw || '').split('\\n').filter(l => l && !/^[!~]/.test(l)).map(l => l.split('|')[0]); \
    const welcome = seen(start), named = !!name && document.body.innerText.includes(name); \
    window.ipc.postMessage(JSON.stringify({cmd: 'checked', result: { \
        projects: all.length, name, lines, welcome, named, hidden: document.hidden, hash: location.hash, \
        purposes: (first?.purposes || []).length, relations: (first?.relations || []).length, flows: (first?.flows || []).length, \
        described: paths.length > 0 && paths.filter(path => (first.purposes || []).some(p => p.subject.replace(/^file:/, '') === path)).length * 2 >= paths.length, \
        example: (first?.purposes || []).find(p => p.subject !== 'project')?.purpose || null, \
        agents: (window.MEMORIE_CONNECT?.agents || []).length, \
        project_shown: all.length > 0 && !welcome && named && lines > 0, \
        width: innerWidth, height: innerHeight }})); })();";

pub struct Check {
    project: Option<Project>,
    /// How long an agent has to join.
    wait: Option<Duration>,
    /// Whether the files must be described too.
    described: bool,
    welcome: Option<Value>,
    joined_ms: Option<u128>,
    /// The last answer of the page, reported when nobody joins in time.
    last: Option<Value>,
    files: i64,
    index_ms: u128,
    window: Instant,
    ready_ms: Option<u128>,
    errors: Vec<String>,
    /// What each step of the tour saw, and how it ended.
    tour: Option<(Vec<Value>, Option<Value>)>,
}

impl Check {
    pub fn start(folder: &Path) -> Result<Self> {
        let started = Instant::now();
        let (project, store) = worker::open(folder)?;
        Ok(Self {
            project: Some(project),
            wait: None,
            described: false,
            welcome: None,
            joined_ms: None,
            last: None,
            files: store.stats()?.files,
            index_ms: started.elapsed().as_millis(),
            window: Instant::now(),
            ready_ms: None,
            errors: Vec::new(),
            tour: None,
        })
    }

    /// Starts on Welcome, so the memory must be empty.
    pub fn empty(wait: Option<Duration>, described: bool) -> Result<Self> {
        ensure!(
            store::registry::list()?.is_empty(),
            "This check needs an empty memory. Set MEMORIE_HOME to a new folder."
        );
        Ok(Self {
            project: None,
            wait,
            described,
            welcome: None,
            joined_ms: None,
            last: None,
            files: 0,
            index_ms: 0,
            window: Instant::now(),
            ready_ms: None,
            errors: Vec::new(),
            tour: None,
        })
    }

    /// Opens every folder and gets ready to walk through them.
    pub fn tour(folders: &[OsString]) -> Result<Self> {
        let mut check = Self::empty(None, false)?;
        let started = Instant::now();
        for folder in folders {
            let (_, store) = worker::open(folder.as_ref())?;
            check.files += store.stats()?.files;
            // In this memory only, so that the errors button has something to show.
            store.record_error(&NewError {
                fingerprint: "tour".into(),
                message: "Made up by the tour".into(),
                path: store.files()?.into_iter().next().map(|file| file.path),
                line: Some(1),
                command: "tour".into(),
            })?;
        }
        check.index_ms = started.elapsed().as_millis();
        check.window = Instant::now();
        check.tour = Some(Default::default());
        Ok(check)
    }

    pub fn tours(&self) -> bool {
        self.tour.is_some()
    }

    /// Keeps what the tour says. True while it goes on.
    pub fn stepped(&mut self, said: &Value) -> bool {
        let Some((steps, end)) = &mut self.tour else { return false };
        if said["done"] == true {
            *end = Some(said.clone());
            return false;
        }
        if said["step"].is_string() {
            steps.push(said.clone());
        }
        true
    }

    /// Something closed the window before the end, so the check says nothing about the page.
    pub fn closed(&mut self) -> i32 {
        self.errors.push("the window was closed before the check ended".into());
        if let Some((_, end)) = &mut self.tour {
            *end = Some(json!({"done": true, "closed": true}));
        }
        self.finish(None).max(1)
    }

    /// Where the picture of a step goes.
    pub fn picture(&self, name: &str) -> Option<PathBuf> {
        let safe = !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        let folder = store::data_dir().ok().filter(|_| self.tours() && safe)?.join("tour");
        fs::create_dir_all(&folder).ok()?;
        Some(folder.join(format!("{name}.png")))
    }

    fn finish_tour(&self, steps: &[Value], end: Option<&Value>) -> i32 {
        let problems = problems(steps, end);
        let ok = problems.is_empty() && self.errors.is_empty();
        println!(
            "{}",
            json!({
                "ok": ok,
                "problems": problems,
                "files": self.files,
                "index_ms": self.index_ms,
                "ready_ms": self.ready_ms,
                "total_ms": self.window.elapsed().as_millis(),
                "steps": steps,
                "errors": self.errors,
            })
        );
        i32::from(!ok)
    }

    pub fn limit(&self) -> Duration {
        self.wait.unwrap_or(if self.tours() { TOUR_LIMIT } else { LIMIT })
    }

    /// Whether to ask the page again: nobody joined yet, or the project is not on screen.
    pub fn still_waiting(&mut self, page: &Value) -> bool {
        if self.wait.is_none() {
            return false;
        }
        self.last = Some(page.clone());
        if self.welcome.is_none() {
            self.welcome = Some(page.clone());
            return true;
        }
        if page["project_shown"] != true {
            return true;
        }
        self.joined_ms.get_or_insert(self.window.elapsed().as_millis());
        self.described && page["described"] != true
    }

    pub fn ready(&mut self) {
        self.ready_ms.get_or_insert(self.window.elapsed().as_millis());
    }

    pub fn error(&mut self, text: String) {
        self.errors.push(text);
    }

    pub fn show(&self) -> String {
        if self.tours() {
            return "window.memorieTour();".to_owned();
        }
        let Some(project) = &self.project else { return String::new() };
        let hash = app::script(&format!("project/{}", project.id));
        format!("{}location.hash = {hash};", worker::update())
    }

    pub fn probe(&self) -> String {
        let Some(project) = &self.project else {
            return WELCOME.to_owned();
        };
        let id = app::script(&project.id);
        format!(
            "window.ipc.postMessage(JSON.stringify({{cmd: 'checked', result: {{
                projects: window.MEMORIE.length,
                shown: location.hash === '#project/' + {id},
                lines: (window.MEMORIE.find(p => p.id === {id})?.raw || '').split('\\n').filter(Boolean).length,
                width: innerWidth, height: innerHeight }}}}));"
        )
    }

    /// Prints the report and returns the exit code.
    pub fn finish(&self, page: Option<Value>) -> i32 {
        if let Some((steps, end)) = &self.tour {
            return self.finish_tour(steps, end.as_ref());
        }
        let page = page.or_else(|| self.last.clone());
        let is = |page: &Option<Value>, what: &str| page.as_ref().is_some_and(|page| page[what] == true);
        let shown = match (&self.project, self.wait) {
            (Some(_), _) => is(&page, "shown"),
            (None, None) => is(&page, "welcome"),
            (None, Some(_)) => {
                is(&self.welcome, "welcome")
                    && is(&page, "project_shown")
                    && (!self.described || is(&page, "described"))
            }
        };
        let name = match &self.project {
            Some(project) => Some(project.name.clone()),
            None => page.as_ref().and_then(|page| Some(page["name"].as_str()?.to_owned())),
        };
        let ok = self.ready_ms.is_some() && self.errors.is_empty() && shown;
        println!(
            "{}",
            json!({
                "ok": ok,
                "project": name,
                "files": self.files,
                "index_ms": self.index_ms,
                "ready_ms": self.ready_ms,
                "welcome": self.welcome,
                "joined_ms": self.joined_ms,
                "page": page,
                "errors": self.errors,
            })
        );
        i32::from(!ok)
    }
}

/// What is wrong in a tour. Times are reported but not judged: without a screen nothing waits for a real frame.
fn problems(steps: &[Value], end: Option<&Value>) -> Vec<String> {
    let mut found = Vec::new();
    match end {
        None => found.push("the tour did not end in time".to_owned()),
        Some(end) => found.extend(end["error"].as_str().map(|error| format!("the tour stopped: {error}"))),
    }
    for step in steps {
        let name = step["step"].as_str().unwrap_or_default();
        let number = |what: &str| step[what].as_u64().unwrap_or(0);
        let errors = step["errors"].as_array().into_iter().flatten().filter_map(Value::as_str);
        found.extend(errors.map(|error| format!("{name}: {error}")));
        if number("lost") > 0 {
            found.push(format!("{name}: a drawing lost its WebGL context"));
        }
    }
    found
}

/// The clock of a page that is not on screen.
pub fn clock(proxy: EventLoopProxy<UserEvent>) {
    thread::spawn(move || {
        while proxy.send_event(UserEvent::Script("window.memorieFrame?.();".to_owned())).is_ok() {
            thread::sleep(FRAME);
        }
    });
}

pub fn later(proxy: EventLoopProxy<UserEvent>, delay: Duration, event: UserEvent) {
    thread::spawn(move || {
        thread::sleep(delay);
        let _ = proxy.send_event(event);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tour_reports_what_a_person_would_notice() {
        let end = json!({"done": true});
        let step = |more: Value| {
            let mut step = json!({"step": "home", "ms": 60, "block": 20, "lost": 0, "errors": []});
            step.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            step
        };
        assert!(problems(&[step(json!({"ms": 9000, "block": 900}))], Some(&end)).is_empty());
        for (bad, said) in [
            (json!({"errors": ["blank canvas"]}), "home: blank canvas"),
            (json!({"lost": 1}), "home: a drawing lost"),
        ] {
            let found = problems(&[step(bad)], Some(&end));
            assert!(found.len() == 1 && found[0].starts_with(said), "{found:?}");
        }
        assert_eq!(problems(&[], None), ["the tour did not end in time"]);
    }
}
