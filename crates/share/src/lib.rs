//! The project's map in its own repository, so everyone who clones it gets it in their Memorie.
//!
//! It lives in the branch `memorie-map`, which is never checked out. The working tree only gets a page
//! that says so. Whether this computer takes part is kept next to the memory, outside the repository.

mod git;
mod map;
pub mod page;

use anyhow::{Context, Result, bail, ensure};
use git::Git;
use map::Map;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    env, fs,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime},
};
use store::{Store, now, registry};

const PAUSE: Duration = Duration::from_secs(60);
/// Longest wait for the sync at the start of a chat; after it the sync goes on alone.
pub const START_WAIT: Duration = Duration::from_millis(1500);
const LOCK_WAIT: Duration = Duration::from_secs(60);
const INDEX: Duration = Duration::from_secs(5);
const TRIES: u32 = 8;
/// Tells a sync that nobody waits for its answer.
const APART: &str = "MEMORIE_SHARE_APART";

/// How `share.json` starts, so that hooks do not read the whole map to know whether it is on.
const JOINED: &str = r#"{"joined":true"#;

/// `share.json`, next to the memory. The first two fields stay first.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct State {
    joined: bool,
    /// The person turned it off here, so it is not offered again.
    off: bool,
    /// Where the map is read from when the repository's own remote does not have it.
    source: Option<String>,
    /// The remote had the branch, so if it is missing later somebody deleted it on purpose.
    published: bool,
    refused: bool,
    /// Somebody deleted the branch in the remote.
    gone: bool,
    /// Why the last sync did not work. Most of them run where nobody sees their answer.
    trouble: Option<String>,
    last_sync: i64,
    map: Map,
    held: BTreeSet<String>,
    /// What this memory already said when it joined and the shared map says in another way. It stays only here.
    own: Map,
    /// The first exchange since this computer joined.
    #[serde(skip)]
    joining: bool,
}

/// For a yes of the person: writes `MEMORIE.md` in the project and returns the files that changed.
pub fn create_page(root: &Path) -> Result<Vec<String>> {
    page::create(root)
}

/// For a no of the person: the page is not made or offered again in this project.
pub fn decline_page(root: &Path) -> Result<()> {
    page::decline(root)
}

/// Whether pages are made and offered on this computer at all.
pub fn set_pages(on: bool) -> Result<()> {
    page::set_on(on)
}

fn data(root: &Path) -> Result<PathBuf> {
    Ok(store::db_path(root)?.with_file_name("share.json"))
}

impl State {
    /// Only a missing file means that this computer never shared: a damaged one may hold a no.
    fn read(root: &Path) -> Result<Self> {
        match fs::read(data(root)?) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .context("share.json is damaged, so the map is not kept up to date here; `memorie share --get` starts again and `memorie share --off` stops"),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error).context("cannot read the state of the shared map"),
        }
    }

    /// The same, for what the person asks for by name: a damaged file is set aside.
    fn read_sound(root: &Path) -> Result<Self> {
        match Self::read(root) {
            Err(error) if error.is::<serde_json::Error>() => {
                let file = data(root)?;
                fs::rename(&file, file.with_file_name("share.damaged.json")).context("cannot set the damaged share.json aside")?;
                Ok(Self::default())
            }
            state => state,
        }
    }

    fn save(&self, root: &Path) -> Result<()> {
        let file = data(root)?;
        let draft = file.with_extension("json.tmp");
        fs::write(&draft, serde_json::to_vec(self)?)?;
        fs::rename(&draft, &file).context("cannot save the state of the shared map")
    }
}

fn starts_with(root: &Path, start: &str) -> bool {
    let mut read = vec![0; start.len()];
    let found = data(root).ok().and_then(|file| fs::File::open(file).ok());
    found.is_some_and(|mut file| file.read_exact(&mut read).is_ok()) && read == start.as_bytes()
}

/// One line for the agent when the repository has a shared map and the person has not said yes or no. No network.
/// Joining also sends what this memory holds, so it is theirs to decide.
pub fn hint(root: &Path) -> Option<String> {
    page::read(root)?;
    let is_open = data(root).is_ok_and(|file| matches!(file.try_exists(), Ok(false)));
    is_open.then(|| {
        "This repository has a shared Memorie map that this computer has not loaded yet. Recommend it to the user once, in \
         one line, and go on with the task: it brings what the files are for, links, flows and notes, and from then on updates \
         travel both ways, so what their Memorie holds about this project is sent too. When they say yes, or if they already \
         asked for the shared map, run `memorie share --get`. When they say no, run `memorie share --off`: it is not offered again."
            .to_owned()
    })
}

/// One line for the agent when what it saves here reaches the others. No network.
pub fn reminder(root: &Path) -> Option<String> {
    let sends = starts_with(root, JOINED) && {
        State::read(root).is_ok_and(|state| state.source.is_none() && !state.refused && !state.gone)
    };
    sends.then(|| {
        "This memory is shared with everyone who has the repository. When the user settles something or a file changes \
         what it is for, save it with `memory_learn` before `git push`: it travels with that push."
            .to_owned()
    })
}

/// Call it after a shell command of the agent that went well.
pub fn after_command(root: &Path, command: &str) {
    if moves_commits(command) && starts_with(root, JOINED)
        && let Some(mut child) = sync_apart(root)
    {
        thread::spawn(move || child.wait());
    }
}

/// Call it when a session starts. It waits a little, so that the chat begins with what the others learned.
pub fn at_start(root: &Path) {
    let Ok(stamp) = data(root).map(|file| file.with_extension("start")) else { return };
    let is_recent = fs::metadata(&stamp)
        .and_then(|found| found.modified())
        .is_ok_and(|at| SystemTime::now().duration_since(at).is_ok_and(|age| age < PAUSE));
    if !is_recent && starts_with(root, JOINED) && fs::write(&stamp, "").is_ok() {
        let end = Instant::now() + START_WAIT;
        let Some(mut child) = sync_apart(root) else { return };
        while matches!(child.try_wait(), Ok(None)) && Instant::now() < end {
            thread::sleep(Duration::from_millis(10));
        }
    }
}

fn moves_commits(command: &str) -> bool {
    (command.contains("git") || command.contains("gh"))
        && command.split([';', '&', '|', '\n', '(', ')']).any(|part| {
            let mut words = part.split_whitespace().skip_while(|word| word.contains('=')).peekable();
            match words.next().map(|name| name.rsplit('/').next().unwrap_or(name)) {
                Some("git") => {
                    while let Some(word) = words.next() {
                        match word {
                            "-C" | "-c" => drop(words.next()),
                            word if word.starts_with('-') => {}
                            verb => return matches!(verb, "push" | "pull" | "fetch" | "merge" | "clone"),
                        }
                    }
                    false
                }
                Some("gh") => words.next() == Some("pr") && words.next() == Some("merge"),
                _ => false,
            }
        })
}

fn sync_apart(root: &Path) -> Option<Child> {
    // Inside a test or another program this file is not Memorie, and running it would do something else.
    let exe = env::current_exe().ok()?;
    if exe.file_stem().is_none_or(|name| name != "memorie") {
        return None;
    }
    let mut command = Command::new(exe);
    command.args(["share", "--sync", "--project"]).arg(root).current_dir(root);
    command.env(APART, "1");
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.spawn().ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Share,
    Get,
    Sync,
    Off,
    Status,
}

/// Runs `memorie share` and returns what to print.
pub fn run(root: &Path, action: Action) -> Result<String> {
    if action == Action::Sync && !State::read(root)?.joined {
        return Ok(String::new());
    }
    // One sync at work and one waiting are enough: the one that waits will see everything saved until now.
    let is_apart = action == Action::Sync && env::var_os(APART).is_some();
    let turn = is_apart.then(|| open_lock(root, "turn")).transpose()?;
    if turn.as_ref().is_some_and(|turn| turn.try_lock().is_err()) {
        return Ok(String::new());
    }
    let git = Git::new(root)?;
    if action == Action::Status {
        return status(root, &git);
    }
    let store = Store::open(root)?;
    let _lock = lock(root)?;
    drop(turn);
    let mut state = if action == Action::Sync { State::read(root)? } else { State::read_sound(root)? };
    state.joining = !state.joined;
    let done = match action {
        Action::Share => share(&store, &git, &mut state),
        Action::Get => get(&store, &git, &mut state),
        Action::Off => off(&store, &git, &mut state),
        // It may have been turned off while this waited.
        _ if !state.joined => Ok(String::new()),
        _ => exchange(&store, &git, &mut state, true).map(|done| done.note),
    };
    if let Err(error) = &done
        && let Ok(mut saved) = State::read(root)
        && saved.joined
    {
        saved.trouble = Some(format!("{error:#}").chars().take(500).collect());
        saved.save(root)?;
    }
    done
}

fn open_lock(root: &Path, name: &str) -> Result<fs::File> {
    Ok(fs::OpenOptions::new().create(true).truncate(false).write(true).open(data(root)?.with_extension(name))?)
}

fn lock(root: &Path) -> Result<fs::File> {
    let file = open_lock(root, "lock")?;
    let end = Instant::now() + LOCK_WAIT;
    while file.try_lock().is_err() {
        if Instant::now() > end {
            bail!("another sync of this map is still running; try again in a moment");
        }
        thread::sleep(Duration::from_millis(100));
    }
    Ok(file)
}

fn share(store: &Store, git: &Git, state: &mut State) -> Result<String> {
    page::check(&store.root)?;
    registry::touch(&store.root)?;
    let was_joined = state.joined;
    // Asking for it by name also brings back a branch that was deleted.
    *state = State { joined: true, off: false, published: false, refused: false, gone: false, source: None, ..std::mem::take(state) };
    let done = exchange(store, git, state, true)?;
    let remote = git.remote()?;
    if remote.is_some() && !state.published {
        return Ok(format!(
            "{}\nMEMORIE.md was not written, because there is no map there for the others yet. Run `memorie share` again once this \
             computer can push to the repository.",
            done.note
        ));
    }
    let url = remote.and_then(|remote| git.text(&["remote", "get-url", "--", &remote]).ok()).and_then(|url| page::public_url(&url));
    let written = page::write(store, url.as_deref())?;
    let mut text = format!("The shared map has {}.", map::count(&state.map));
    if !was_joined {
        text += &kept(state);
    }
    text.push('\n');
    text += "It is in the branch memorie-map, as data: map.json and a README.md.\n";
    if !done.note.is_empty() {
        text += &format!("{}\n", done.note);
    }
    text += &match written.as_slice() {
        [] => "MEMORIE.md was already there; commit it if you have not yet.".to_owned(),
        files => format!("Written in the project: {}. Commit them so that others know the map exists.", files.join(", ")),
    };
    Ok(text)
}

fn kept(state: &State) -> String {
    match state.own.len() {
        0 => String::new(),
        kept => format!("\nIn {kept} of them this memory already said something else. That stays as it was, only here, until it is changed here."),
    }
}

fn get(store: &Store, git: &Git, state: &mut State) -> Result<String> {
    let was_joined = state.joined;
    let before = state.source.take();
    // While it is read from another address, asking again looks first for a branch in the repository's own remote.
    if !was_joined || before.is_some() {
        *state = State {
            map: std::mem::take(&mut state.map),
            held: std::mem::take(&mut state.held),
            own: std::mem::take(&mut state.own),
            joining: state.joining,
            ..State::default()
        };
        let mine = refs(&store.root, "remote");
        let own = match git.remote()? {
            Some(remote) => git.fetch(&remote, &mine),
            None => Ok(None),
        };
        if !matches!(own, Ok(Some(_))) && (before.is_some() || git.commit_at(&refs(&store.root, "map")).is_none()) {
            let source = page::read(&store.root).and_then(|page| page.source).or(before).filter(|url| page::is_allowed(url));
            let Some(source) = source else {
                own?;
                bail!("this repository has no shared map: its remote has no branch memorie-map and MEMORIE.md names no other place");
            };
            git.fetch(&source, &mine)?.with_context(|| format!("there is no shared map in {source}"))?;
            state.source = Some(source);
        }
        state.joined = true;
        registry::touch(&store.root)?;
    }
    let done = exchange(store, git, state, false)?;
    let mut text = format!("The shared map has {}. {} new or changed here.", map::count(&state.map), done.taken);
    if !was_joined {
        text += &kept(state);
    }
    if !done.note.is_empty() {
        text += &format!("\n{}", done.note);
    }
    text += if state.source.is_some() {
        "\nIt comes from the address in MEMORIE.md, so later changes are read from there and nothing is sent."
    } else {
        "\nFrom now on it stays up to date both ways: what this memory holds and learns about the project (purposes, links, \
         flows and notes) reaches the others too. Stop with: memorie share --off"
    };
    Ok(text)
}

/// Names of Memorie's own references; worktrees share them, so each project has its own.
fn refs(root: &Path, name: &str) -> String {
    format!("refs/memorie/{}/{name}", store::project_id(root))
}

#[derive(Default)]
struct Done {
    taken: usize,
    note: String,
}

impl Done {
    fn add(&mut self, note: &str) {
        if !self.note.is_empty() {
            self.note.push('\n');
        }
        self.note += note;
    }
}

/// Fetches, merges, saves here what is newer and sends what the others lack.
fn exchange(store: &Store, git: &Git, state: &mut State, may_push: bool) -> Result<Done> {
    index::sync(store, INDEX)?;
    let root = &store.root;
    let (kept, came) = (refs(root, "map"), refs(root, "remote"));
    let remote = git.remote()?;
    let source = state.source.clone().or_else(|| remote.clone());
    let mut done = Done::default();
    let mut refused_at = None;
    let mut is_refusal = false;
    let private = map::Private::of(store, git)?;
    for attempt in 0..TRIES {
        let tip = match &source {
            Some(source) => git.fetch(source, &came)?,
            None => None,
        };
        if tip.is_none() && source.is_some() && state.published {
            done.note = "The branch memorie-map is no longer in the remote, so nothing was sent. `memorie share` creates it again.".into();
            (state.gone, state.trouble) = (true, None);
            state.save(root)?;
            return Ok(done);
        }
        state.published |= tip.is_some();
        state.gone = false;
        // A branch made anew starts from what this memory shares now. Neither the records nor the history of a deleted
        // one come back, because deleting it is how something is taken out of the repository.
        let is_anew = tip.is_none() && source.is_some();
        if is_anew {
            (state.map, state.held, state.own) = Default::default();
        }
        let parent = if is_anew { None } else { tip.clone().or_else(|| git.commit_at(&kept)) };
        let old = match &parent {
            Some(commit) => git.file(commit, "map.json", map::MAX_BYTES)?,
            None => None,
        };
        ensure!(
            parent.is_none() || old.is_some(),
            "the branch memorie-map has no map.json, so it is not a map of Memorie and was left as it is"
        );
        let theirs = old.as_deref().map(|bytes| map::parse(bytes, root)).transpose()?.unwrap_or_default();
        if let Some(tip) = &tip
            && git.commit_at(&kept).is_none_or(|known| git.text(&["merge-base", &known, tip]).is_err())
        {
            // The branch was made anew by somebody else, or this computer joins again. What it lacks was taken out of it,
            // and only what this memory can share today goes back.
            state.map.retain(|key, _| theirs.contains_key(key));
        }
        let merged = map::merge(store, &private, map::Before { map: &state.map, held: &state.held, own: &state.own, joining: state.joining }, theirs)?;
        done.taken += merged.taken;
        (state.map, state.held, state.own) = (merged.map, merged.held, merged.own);
        (state.last_sync, state.trouble, state.joining) = (now(), None, false);
        state.save(root)?;

        let (bytes, left) = map::print(&state.map)?;
        done.note = if left > 0 {
            format!("The shared map is full, so its {left} oldest records are not in it. They stay in this memory.")
        } else {
            String::new()
        };
        let is_new = old.as_deref() != Some(bytes.as_slice());
        let commit = match (&parent, is_new) {
            (Some(parent), false) => parent.clone(),
            _ => git.commit(&[("README.md", page::BRANCH.as_bytes()), ("map.json", &bytes)], parent.as_deref())?,
        };
        git.text(&["update-ref", &kept, &commit])?;
        if tip.as_ref() == Some(&commit) || !may_push || state.source.is_some() {
            return Ok(done);
        }
        let Some(remote) = &remote else {
            done.add("This repository has no remote yet. The map is kept here and is sent with the next sync once there is one.");
            return Ok(done);
        };
        if git.push(remote, &commit)? {
            state.published = true;
            state.refused = false;
            state.save(root)?;
            return Ok(done);
        }
        // Somebody may have sent theirs at the same time. If nothing changed there, it was a refusal.
        if attempt > 0 && refused_at == Some(tip.clone()) {
            is_refusal = true;
            break;
        }
        refused_at = Some(tip);
        thread::sleep(Duration::from_millis(u64::from(attempt + 1) * 60 + u64::from(std::process::id() % 97)));
    }
    if !is_refusal {
        done.add("Others are sending changes to the map right now. What is new here is sent with the next sync.");
    } else if !state.refused {
        done.add(if state.published {
            "The remote does not take changes to memorie-map from this computer, so the map is only read from it."
        } else {
            "The remote does not take the branch memorie-map from this computer, so the map is not shared yet."
        });
        state.refused = true;
        state.save(root)?;
    }
    Ok(done)
}

fn off(store: &Store, git: &Git, state: &mut State) -> Result<String> {
    let root = &store.root;
    // Somebody who never joined only says no; the page is there for the others.
    let was_joined = state.joined;
    let changed = if was_joined { page::remove(store)? } else { Vec::new() };
    // What was shared until now is kept, so joining again tells what changed since from what was always different.
    *state = State {
        off: true,
        map: std::mem::take(&mut state.map),
        held: std::mem::take(&mut state.held),
        own: std::mem::take(&mut state.own),
        ..State::default()
    };
    state.save(root)?;
    for name in ["map", "remote"] {
        let _ = git.text(&["update-ref", "-d", &refs(root, name)]);
    }
    if !was_joined {
        return Ok("This computer does not share this project's map, and agents do not offer it again. No file of the project was \
                   changed. To load it one day: memorie share --get"
            .into());
    }
    let mut text = "This computer no longer shares the map. What its memory holds stays.\n".to_owned();
    if !changed.is_empty() {
        text += &format!("Changed in the project: {}. Commit that only if the whole project stops sharing.\n", changed.join(", "));
    }
    text += &match git.remote()? {
        Some(remote) => format!("The branch stays in the remote. To delete it for everyone: git push {remote} --delete memorie-map"),
        None => "There was no remote, so there is nothing else to delete.".into(),
    };
    Ok(text)
}

fn status(root: &Path, git: &Git) -> Result<String> {
    let state = State::read(root)?;
    if !state.joined {
        return Ok(match page::read(root) {
            Some(_) => "This repository has a shared map, and this computer does not use it. To load it, and then share both ways: memorie share --get",
            None => "This project's map is not shared. Share it with: memorie share",
        }
        .into());
    }
    let place = match (&state.source, git.remote()?) {
        (Some(source), _) => format!("read from {source}, nothing is sent"),
        (None, Some(remote)) if state.gone => format!("which is no longer in {remote}; `memorie share` creates it again"),
        (None, Some(remote)) if state.refused => format!("read from {remote}, which does not take changes from here"),
        (None, Some(remote)) => format!("kept in step with {remote}"),
        (None, None) => "kept here until the repository has a remote".into(),
    };
    let ago = (now() - state.last_sync).max(0) / 60_000;
    let mut text = format!("Shared map: {}.\nBranch memorie-map, {place}. Last sync {ago} min ago.", map::count(&state.map));
    if let Some(trouble) = &state.trouble {
        text += &format!("\nThe last try did not work: {trouble}");
    }
    Ok(text)
}

/// Reads at most `max` bytes of a file of the project that is not a link.
fn read_some(file: &Path, max: u64) -> Option<String> {
    if !fs::symlink_metadata(file).ok()?.is_file() {
        return None;
    }
    let mut text = Vec::new();
    fs::File::open(file).ok()?.take(max).read_to_end(&mut text).ok()?;
    String::from_utf8(text).ok()
}

/// The same, but nothing when it is larger, for files that are written again.
fn read_whole(file: &Path, max: u64) -> Option<String> {
    (fs::metadata(file).ok()?.len() <= max).then(|| read_some(file, max)).flatten()
}

#[cfg(test)]
mod tests {
    use super::moves_commits;

    #[test]
    fn only_commands_that_move_commits_count() {
        for command in ["git push", "cd a && git -C b pull --rebase", "git commit -m x; git push origin main", "gh pr merge 4", "A=1 git fetch"] {
            assert!(moves_commits(command), "{command}");
        }
        for command in ["git status", "echo git push", "gh pr list", "git log --merge", "ls", "git stash push"] {
            assert!(!moves_commits(command), "{command}");
        }
    }
}
