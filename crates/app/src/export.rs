use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    env,
    fmt::Write as _,
    fs,
    io::Read as _,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, PoisonError, atomic::{AtomicU64, Ordering}},
    thread,
    time::{Duration, Instant},
};
use store::{FlowStep, Store, registry::Project};

const MAX_CHATS: usize = 40;
const TITLE_CHARS: usize = 80;
const TEXT_CHARS: usize = 180;
/// A whole note, as long as agents may write it. The map cuts its own label.
const NOTE_CHARS: usize = 2000;
/// The map of the project that Memorie keeps for every agent, in the project itself.
const SHARED_MAP: &str = "MEMORIE.md";
const DOCUMENT_BYTES: u64 = 64 * 1024;
const MIN_REQUEST_CHARS: usize = 12;
/// An agent's own save can reach the disk a little after its edit is recorded.
const SAVE_MARGIN_MS: i64 = 60_000;
const SLOW_SIZES: Duration = Duration::from_millis(40);
const SIZES_REST: u32 = 30;
/// Reading every changed chat again costs more than the rest of the page.
const SAVED_REST: Duration = Duration::from_secs(60);

/// One project as `ui/format.js` reads it. The interface can also show a cost change (`cut`), but
/// the usage table only counts characters, so none is claimed.
#[derive(Debug, Serialize)]
struct Card {
    id: String,
    kind: &'static str,
    name: String,
    root: String,
    /// Its folder is not there now. What is known about it is kept.
    missing: bool,
    /// How much each folder takes on disk. The empty path is the whole project.
    sizes: BTreeMap<String, String>,
    /// What is failing now, latest first.
    failing: Vec<Failure>,
    /// When an agent last used this memory, and which one.
    used: Option<Used>,
    #[serde(flatten)]
    spending: Spending,
    raw: String,
    purposes: Vec<Meaning>,
    relations: Vec<Tie>,
    flows: Vec<Story>,
}

/// Tokens of the chats of a project, as whole numbers.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Spending {
    /// What the agent processed. Nothing until it was measured.
    spent: Option<i64>,
    /// What it did not process thanks to Memorie, less what Memorie added. Can be negative. Nothing until there
    /// is enough to measure it.
    saved: Option<i64>,
    /// The parts of what was saved: light subagents, earlier compaction, shorter outputs, and what Memorie added.
    #[serde(default, rename = "savedBy")]
    parts: Option<[i64; 4]>,
}

impl From<meter::Totals> for Spending {
    fn from(totals: meter::Totals) -> Self {
        Self { spent: i64::try_from(totals.spent).ok(), saved: Some(totals.saved), parts: Some(totals.parts) }
    }
}

#[derive(Debug, Serialize)]
struct Failure {
    path: Option<String>,
    line: Option<i64>,
    message: String,
    command: String,
}

#[derive(Debug, Serialize)]
struct Used {
    minutes: i64,
    by: String,
}

#[derive(Debug, Serialize)]
struct Meaning {
    subject: String,
    purpose: String,
    author: String,
    old: bool,
}

#[derive(Debug, Serialize)]
struct Tie {
    from: String,
    to: String,
    kind: String,
    why: String,
    author: String,
}

#[derive(Debug, Serialize)]
struct Story {
    name: String,
    steps: Vec<FlowStep>,
    why: Option<String>,
    author: String,
}

/// The projects as a JSON array.
pub fn export(projects: &[Project]) -> String {
    read(projects).0
}

/// The projects as a JSON array, and why some could not be read now. Those stay as they were last read, or
/// are left out when they never were.
pub fn read(projects: &[Project]) -> (String, Vec<String>) {
    static LAST: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    let (cards, problems) = keep_last(&mut last, projects, |project| Ok(script(&card(project)?)));
    (format!("[{}]", cards.join(",")), problems)
}

fn keep_last(
    last: &mut HashMap<String, String>,
    projects: &[Project],
    read: impl Fn(&Project) -> Result<String>,
) -> (Vec<String>, Vec<String>) {
    last.retain(|id, _| projects.iter().any(|project| project.id == *id));
    let (mut cards, mut problems) = (Vec::new(), Vec::new());
    for project in projects.iter().filter(|project| project.root.is_dir() || has_memory(project)) {
        // One damaged memory must not take the other projects off the screen.
        let card = catch_unwind(AssertUnwindSafe(|| read(project)))
            .unwrap_or_else(|_| Err(anyhow!("Memorie failed while reading it")));
        match card {
            Ok(card) => {
                cards.push(card.clone());
                last.insert(project.id.clone(), card);
            }
            Err(error) => {
                problems.push(format!("Cannot read the memory of {}: {error:#}", project.name));
                cards.extend(last.get(&project.id).cloned());
            }
        }
    }
    (cards, problems)
}

/// The `data.js` the page loads first. `user` is who it greets, or nothing.
pub fn page_data(projects: &[Project], user: &str) -> String {
    format!(
        "window.MEMORIE_USER = {};\nwindow.MEMORIE_AGENTS = {};\nwindow.MEMORIE_CONNECT = {};\nwindow.MEMORIE = {};\n",
        script(user),
        script(&agent::clients()),
        script(&connect_data()),
        export(projects)
    )
}

/// How to connect each agent, or nothing when there is no home folder.
pub fn connect_data() -> serde_json::Value {
    let Ok(launcher) = agent::launcher() else { return serde_json::Value::Null };
    serde_json::json!({"agents": agent::connect_options(&launcher)})
}

/// The text the page shows for an agent.
pub fn connect_text(launcher: &Path, agent: &str, manual: bool) -> Option<String> {
    let option = agent::connect_options(launcher).into_iter().find(|option| option.id == agent)?;
    Some(if manual { option.manual.text } else { option.auto })
}

/// JSON that is also safe inside a script.
pub fn script<T: Serialize + ?Sized>(value: &T) -> String {
    serde_json::to_string(value)
        .unwrap_or_else(|_| "null".to_owned())
        .replace('<', "\\u003c")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn home() -> Option<PathBuf> {
    env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

fn has_memory(project: &Project) -> bool {
    store::db_path(&project.root).is_ok_and(|db| db.is_file())
}

fn card(project: &Project) -> Result<Card> {
    fill(project, &Store::open(&project.root)?, spending(&project.root))
}

fn fill(project: &Project, store: &Store, spending: Spending) -> Result<Card> {
    Ok(Card {
        id: project.id.clone(),
        kind: if project.root.join(".git").exists() { "repo" } else { "folder" },
        name: project.name.clone(),
        root: shown_path(&project.root),
        missing: !project.root.is_dir(),
        sizes: sizes(&project.root)
            .into_iter()
            .map(|(folder, bytes)| (folder, size(bytes as i64)))
            .collect(),
        failing: store
            .open_errors()?
            .into_iter()
            .map(|error| Failure {
                path: error.path,
                line: error.line,
                message: short(&homely(&error.message), TEXT_CHARS),
                command: short(&homely(bare(&error.command)), TITLE_CHARS),
            })
            .collect(),
        used: store
            .last_use()?
            .map(|(ts, by)| Used { minutes: (store::now() - ts).max(0) / 60_000, by }),
        spending,
        raw: raw(store)?,
        purposes: store
            .purposes()?
            .into_iter()
            .map(|p| Meaning {
                subject: p.subject,
                purpose: p.purpose,
                author: p.author,
                old: p.may_be_old,
            })
            .collect(),
        relations: store
            .relations()?
            .into_iter()
            .map(|r| Tie { from: r.src, to: r.dst, kind: r.kind, why: r.why, author: r.author })
            .collect(),
        flows: store
            .flows()?
            .into_iter()
            .map(|f| Story { name: f.name, steps: f.steps, why: f.why, author: f.author })
            .collect(),
    })
}

/// Sizes that were slow to add up, when they were ready, and how long they took.
type Slow = HashMap<PathBuf, (Instant, Duration, BTreeMap<String, u64>)>;

/// Adding up a large project takes time, so it may only use a small share of it: one that takes 100 ms
/// is added up at most every 3 seconds, and small ones always.
fn sizes(root: &Path) -> BTreeMap<String, u64> {
    static SLOW: LazyLock<Mutex<Slow>> = LazyLock::new(Mutex::default);
    let slow = || SLOW.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((ready, took, sizes)) = slow().get(root)
        && ready.elapsed() < *took * SIZES_REST
    {
        return sizes.clone();
    }
    let start = Instant::now();
    let sizes = index::sizes(root);
    let took = start.elapsed();
    if took >= SLOW_SIZES {
        slow().insert(root.to_owned(), (Instant::now(), took, sizes.clone()));
    } else {
        slow().remove(root);
    }
    sizes
}

/// What each project spent and saved, by the folder where Claude Code keeps its chats.
type Totals = HashMap<String, Spending>;

/// The last known figures, and when they were last looked for.
#[derive(Default)]
struct Measured {
    totals: Option<Totals>,
    asked: Option<Instant>,
    busy: bool,
}

/// Grows each time the figures change, so that the page can get them without waiting for its next look.
static MEASURED: AtomicU64 = AtomicU64::new(0);

/// A number that changes when what the projects spent or saved does.
pub fn measured() -> u64 {
    MEASURED.load(Ordering::Relaxed)
}

/// What a project spent and saved, as last measured. It never waits: when that is old, it is measured again in
/// the background and a later export has it.
fn spending(root: &Path) -> Spending {
    static KNOWN: LazyLock<Mutex<Measured>> = LazyLock::new(Mutex::default);
    let ask = || {
        if shares_chats(root, &store::registry::list().ok()?) {
            return None;
        }
        let (home, file) = (home()?, store::data_dir().ok()?.join("saved.json"));
        last_known(&KNOWN, &file, root, move || {
            let totals = meter::measured(&home).totals_by_folder();
            totals.into_iter().map(|(folder, totals)| (folder, totals.into())).collect()
        })
    };
    ask().unwrap_or_default()
}

/// Where Claude Code keeps the chats of a project.
fn chats_folder(root: &Path) -> String {
    meter::folder_name(&root.canonicalize().unwrap_or_else(|_| root.to_owned()))
}

/// Claude Code writes every sign of a path as `-`, so `my.app` and `my-app` have their chats together. Nobody
/// can tell whose they are by the folder, and each would show the savings of both.
fn shares_chats(root: &Path, projects: &[Project]) -> bool {
    let folder = chats_folder(root);
    projects.iter().any(|other| other.root != root && chats_folder(&other.root) == folder)
}

fn last_known(
    known: &'static Mutex<Measured>,
    file: &Path,
    root: &Path,
    measure: impl FnOnce() -> Totals + Send + 'static,
) -> Option<Spending> {
    let lock = || known.lock().unwrap_or_else(PoisonError::into_inner);
    let mut now = lock();
    now.totals.get_or_insert_with(|| read_totals(file));
    if !now.busy && now.asked.is_none_or(|asked| asked.elapsed() >= SAVED_REST) {
        (now.busy, now.asked) = (true, Some(Instant::now()));
        let file = file.to_owned();
        thread::spawn(move || {
            let totals = catch_unwind(AssertUnwindSafe(measure)).ok();
            let mut now = lock();
            now.busy = false;
            now.asked = Some(Instant::now());
            if let Some(totals) = totals.filter(|totals| now.totals.as_ref() != Some(totals)) {
                // Only for the first page after the app opens again.
                let _ = write_totals(&file, &totals);
                now.totals = Some(totals);
                MEASURED.fetch_add(1, Ordering::Relaxed);
            }
        });
    }
    now.totals.as_ref()?.get(&chats_folder(root)).copied()
}

fn read_totals(file: &Path) -> Totals {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Entry {
        Now(Spending),
        /// Versions up to 0.1.3 only kept what was saved.
        Saved(i64),
    }
    let entries: HashMap<String, Entry> =
        fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    let spending = |entry| match entry {
        Entry::Now(spending) => spending,
        Entry::Saved(saved) => Spending { saved: Some(saved), ..Spending::default() },
    };
    entries.into_iter().map(|(folder, entry)| (folder, spending(entry))).collect()
}

fn write_totals(file: &Path, totals: &Totals) -> Result<()> {
    let draft = file.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&draft, serde_json::to_vec(totals)?)?;
    Ok(fs::rename(draft, file)?)
}

fn shown_path(root: &Path) -> String {
    match home().and_then(|home| root.strip_prefix(home).ok().map(Path::to_path_buf)) {
        Some(inside) => format!("~/{}", inside.display()),
        None => root.display().to_string(),
    }
}

fn raw(store: &Store) -> Result<String> {
    let now = store::now();
    let minutes = |ts: i64| (now - ts).max(0) / 60_000;
    let mut out = String::new();

    let mut links: HashMap<String, Vec<String>> = HashMap::new();
    for (src, dst) in store.links()? {
        links.entry(src).or_default().push(dst);
    }
    let mut errors: HashMap<String, (usize, String)> = HashMap::new();
    for error in store.open_errors()? {
        if let Some(path) = error.path {
            errors.entry(path).or_insert((0, error.message)).0 += 1;
        }
    }

    let requests = requests(store)?;
    for file in store.files()? {
        // Without a hash the file was edited by an agent but is not in the project: ignored or deleted.
        if file.hash.is_empty() {
            continue;
        }
        let changed = file.last_change_ts.unwrap_or(0);
        let by_agent = changed > 0 && file.mtime <= changed + SAVE_MARGIN_MS;
        let (author, when, text) = if by_agent {
            (
                author(file.last_author.as_deref()),
                changed,
                requests
                    .get(&file.path)
                    .or(file.last_change.as_ref())
                    .unwrap_or(&file.summary)
                    .as_str(),
            )
        } else {
            (String::new(), file.mtime, file.summary.as_str())
        };
        // This one is written to be read, so it is shown instead of what was last asked for.
        let words = if file.path == SHARED_MAP { document(&store.root.join(SHARED_MAP)) } else { None };
        let text = words.unwrap_or_else(|| short(text, TEXT_CHARS));
        write!(
            out,
            "{}|{}|{}|{}|{}|{}|{}|{}",
            path_field(&file.path),
            weight(file.tokens),
            size(file.size),
            file.edits,
            author,
            minutes(when),
            field(&text),
            references(links.get(&file.path).into_iter().flatten()),
        )?;
        if let Some((count, message)) = errors.get(&file.path) {
            write!(out, "|{count} {}", field(&short(&homely(message), TEXT_CHARS)))?;
        }
        out.push('\n');
    }

    for note in store.notes(Some("current"))? {
        let kind = match note.kind.as_str() {
            "decision" => "Decision",
            "failed_attempt" => "Failed",
            "todo" => "Task",
            _ => "Fact",
        };
        let why = note.why.as_deref().or(note.evidence.as_deref()).unwrap_or("");
        writeln!(
            out,
            "!{kind}|{}|1|{}|{}|{}|{}|{}|{}",
            weight(tokens(note.text.len() + why.len())),
            author(Some(&note.author)),
            minutes(note.ts),
            field(&whole(&note.text)),
            field(&whole(why)),
            references(note.files.iter().map(|file| &file.path)),
            note.id,
        )?;
    }
    chats(store, &mut out, minutes)?;
    Ok(out)
}

/// What was asked for in the chat that last edited each file. Tiny replies such as "go on" say nothing.
fn requests(store: &Store) -> Result<HashMap<String, String>> {
    let mut query = store.conn.prepare(
        "SELECT e.path,
                (SELECT SUBSTR(v.body, 1, 600) FROM events v
                 WHERE v.session = e.session AND v.kind = 'prompt' AND v.ts <= e.ts
                 ORDER BY v.id DESC LIMIT 1)
         FROM edits e WHERE e.id IN (SELECT MAX(id) FROM edits GROUP BY path)",
    )?;
    let rows = query.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
    })?;
    let mut found = HashMap::new();
    for row in rows {
        if let (path, Some(asked)) = row?
            && short(&asked, TEXT_CHARS).chars().count() >= MIN_REQUEST_CHARS
        {
            found.insert(path, asked);
        }
    }
    Ok(found)
}

fn chats(store: &Store, out: &mut String, minutes: impl Fn(i64) -> i64) -> Result<()> {
    let mut totals = store.conn.prepare(
        "SELECT COALESCE(SUM(kind = 'prompt'), 0), COALESCE(SUM(LENGTH(body)), 0),
                (SELECT SUBSTR(body, 1, 600) FROM events
                 WHERE session = ?1 AND kind = 'prompt' ORDER BY id LIMIT 1),
                (SELECT SUBSTR(body, 1, 600) FROM events
                 WHERE session = ?1 AND kind = 'reply' ORDER BY id DESC LIMIT 1)
         FROM events WHERE session = ?1",
    )?;
    let mut edited = store
        .conn
        .prepare("SELECT DISTINCT path FROM edits WHERE session = ?1 ORDER BY path")?;
    let mut shown = 0;
    for session in store.sessions()? {
        if shown == MAX_CHATS {
            break;
        }
        let (prompts, chars, first, last) = totals.query_row([&session.id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })?;
        let Some(first) = first else { continue };
        let paths = edited
            .query_map([&session.id], |row| row.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        writeln!(
            out,
            "~|{}|{prompts}|{}|{}|{}|{}|{}",
            weight(tokens(chars as usize)),
            author(Some(&session.agent)),
            minutes(session.last_seen),
            field(&short(&first, TITLE_CHARS)),
            field(&short(last.as_deref().unwrap_or(""), TEXT_CHARS)),
            references(&paths),
        )?;
        shown += 1;
    }
    Ok(())
}

/// Letters for the agents the page draws from the start, the id of any other.
fn author(name: Option<&str>) -> String {
    let name = name.unwrap_or("").to_ascii_lowercase();
    match name.as_str() {
        "claude" => "C".into(),
        "codex" => "X".into(),
        "you" | "user" => "Y".into(),
        _ => field(&name),
    }
}

fn tokens(chars: usize) -> i64 {
    chars.div_ceil(4) as i64
}

/// Thousands of tokens, never zero so that everything has a size on the map.
fn weight(tokens: i64) -> String {
    format!("{:.2}", (tokens as f64 / 1000.0).max(0.01))
}

fn size(bytes: i64) -> String {
    match bytes as f64 {
        b if b < 1024.0 => format!("{bytes} B"),
        b if b < 1024.0 * 1024.0 => format!("{:.1} KB", b / 1024.0),
        b => format!("{:.1} MB", b / 1024.0 / 1024.0),
    }
}

/// All the lines of a note as one.
fn whole(text: &str) -> String {
    short(&text.split_whitespace().collect::<Vec<_>>().join(" "), NOTE_CHARS)
}

/// The start of a Markdown file as a person reads it: its lines, without its title, comments and marks.
fn document(path: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    fs::File::open(path).ok()?.take(DOCUMENT_BYTES).read_to_end(&mut bytes).ok()?;
    let text = plain(&String::from_utf8_lossy(&bytes));
    (!text.is_empty()).then(|| homely(&text))
}

fn plain(markdown: &str) -> String {
    let mut text = String::new();
    let mut rest = markdown;
    while let Some((before, comment)) = rest.split_once("<!--") {
        text += before;
        rest = comment.split_once("-->").map_or("", |(_, after)| after);
    }
    text += rest;
    let mut out = String::new();
    for line in text.lines().map(str::trim_end) {
        let line = if line.starts_with('#') { line.trim_start_matches('#').trim_start() } else { line };
        if line.is_empty() && (out.is_empty() || out.ends_with("\n\n")) {
            continue;
        }
        out += &line.replace("**", "").replace('`', "");
        out.push('\n');
    }
    // The card already has the name of the file as its title.
    if let Some((title, body)) = out.split_once('\n')
        && text.trim_start().starts_with("# ")
        && !body.trim().is_empty()
        && !title.is_empty()
    {
        out = body.to_owned();
    }
    let out = out.trim();
    match out.char_indices().nth(NOTE_CHARS) {
        // A line cut in two reads as a mistake.
        Some((end, _)) => format!("{}\n\u{2026}", out[..end].rsplit_once('\n').map_or(&out[..end], |(whole, _)| whole).trim_end()),
        None => out.to_owned(),
    }
}

/// The text with the home folder as `~`, which is shorter and does not show who uses the computer.
pub fn homely(text: &str) -> String {
    home().map_or_else(|| text.to_owned(), |home| without_home(text, &home.to_string_lossy()))
}

fn without_home(text: &str, home: &str) -> String {
    let home = home.trim_end_matches(['/', '\\']);
    if home.is_empty() {
        return text.to_owned();
    }
    let mut parts = text.split(home);
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        // `/home/ann` is not the start of `/home/anna`.
        let is_longer = part.starts_with(|c: char| c.is_alphanumeric() || "-_.".contains(c));
        out += if is_longer { home } else { "~" };
        out += part;
    }
    out
}

/// A command without the folder it moves to and the variables it sets first, which say little about it.
fn bare(command: &str) -> &str {
    let mut rest = command.trim_start();
    loop {
        let after = if let Some(folder) = rest.strip_prefix("cd ") {
            let end = word_end(folder);
            end.and_then(|end| folder[end..].trim_start_matches([' ', '\t']).strip_prefix(['&', ';', '\n']))
        } else {
            let name = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(0);
            let is_set = name > 0 && !rest.starts_with(|c: char| c.is_ascii_digit()) && rest[name..].starts_with('=');
            if is_set { word_end(&rest[name..]).map(|end| &rest[name + end..]) } else { None }
        };
        let after = after.map(|after| after.trim_start_matches(|c: char| c.is_whitespace() || "&;".contains(c)));
        match after {
            Some(after) if !after.is_empty() => rest = after,
            _ => return rest,
        }
    }
}

/// Where the first word ends, quotes included. Nothing when it runs another command, or never ends.
fn word_end(text: &str) -> Option<usize> {
    let (mut quote, mut escaped) = (None, false);
    for (at, c) in text.char_indices() {
        match (quote, c) {
            _ if escaped => escaped = false,
            (None | Some('"'), '\\') => escaped = true,
            (_, '`') => return None,
            (_, '(') if text[..at].ends_with('$') => return None,
            (Some(open), _) if open == c => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, _) if c.is_whitespace() || "&;".contains(c) => return Some(at),
            _ => {}
        }
    }
    quote.is_none().then_some(text.len())
}

/// The first line with text, cut at `max` characters.
fn short(text: &str, max: usize) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    if line.chars().count() <= max {
        return line.to_owned();
    }
    let cut: String = line.chars().take(max - 1).collect();
    format!("{}\u{2026}", cut.trim_end())
}

fn field(text: &str) -> String {
    text.replace('%', "%25")
        .replace('|', "%7C")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

fn path_field(path: &str) -> String {
    let safe = field(path);
    match safe.as_bytes().first() {
        Some(b'!') => format!("%21{}", &safe[1..]),
        Some(b'~') => format!("%7E{}", &safe[1..]),
        _ => safe,
    }
}

fn references<'a>(paths: impl IntoIterator<Item = &'a String>) -> String {
    paths
        .into_iter()
        .map(|path| field(path).replace(' ', "%20"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use store::{FileRow, NewError, NewEvent, NewNote};

    fn project() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_at(&dir.path().join("memory.db"), dir.path()).unwrap();
        (dir, store)
    }

    fn file(path: &str) -> FileRow {
        FileRow {
            path: path.into(),
            hash: "h".into(),
            size: 2048,
            mtime: store::now() - 5 * 60_000,
            tokens: 512,
            summary: "Reads a | b\nsecond".into(),
            ..Default::default()
        }
    }

    #[test]
    fn writes_escaped_lines_with_real_numbers_only() {
        let (_dir, store) = project();
        store.upsert_file(&file("!odd|100%.ts")).unwrap();
        store.upsert_file(&file("src/a b.ts")).unwrap();
        store
            .set_links("src/a b.ts", &["!odd|100%.ts".into(), "x y.ts".into()])
            .unwrap();
        for message in ["Bad | type", "Other"] {
            store
                .record_error(&NewError {
                    fingerprint: message.into(),
                    message: message.into(),
                    path: Some("src/a b.ts".into()),
                    line: None,
                    command: "test".into(),
                })
                .unwrap();
        }
        let raw = raw(&store).unwrap();
        let lines: Vec<_> = raw.lines().collect();
        assert_eq!(lines[0], "%21odd%7C100%25.ts|0.51|2.0 KB|0||5|Reads a %7C b|");
        assert!(lines[1].starts_with(
            "src/a b.ts|0.51|2.0 KB|0||5|Reads a %7C b|!odd%7C100%25.ts x%20y.ts|2 "
        ));
        assert_eq!(lines.len(), 2);
    }

    #[test]
    fn a_project_that_cannot_be_read_stays_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let projects = ["a", "b", "c"].map(|name| Project {
            id: name.into(),
            root: dir.path().into(),
            name: name.into(),
            last_opened: 0,
        });
        let mut last = HashMap::new();
        let whole = |project: &Project| Ok(format!("{}1", project.id));
        let broken = |project: &Project| match project.id.as_str() {
            "a" => Ok("a2".to_owned()),
            "b" => Err(anyhow!("busy")),
            _ => panic!("damaged (expected)"),
        };
        let (cards, problems) = keep_last(&mut last, &projects, broken);
        assert_eq!((cards, problems.len()), (vec!["a2".to_owned()], 2));
        assert_eq!(problems[0], "Cannot read the memory of b: busy");
        assert_eq!(keep_last(&mut last, &projects, whole).0, ["a1", "b1", "c1"]);
        assert_eq!(keep_last(&mut last, &projects, broken).0, ["a2", "b1", "c1"]);
        // A project that is no longer in the list is not kept in memory.
        assert!(keep_last(&mut last, &projects[..1], broken).1.is_empty() && last.len() == 1);
    }

    #[test]
    fn a_failing_command_starts_with_what_matters() {
        for (command, shown) in [
            ("cd /w/shop && git status", "git status"),
            ("cd \"/w/my shop; old\" && A=1 B='x y' npm test", "npm test"),
            ("cd /w/shop\ncargo test", "cargo test"),
            ("S=/tmp/x; cd $S; ./run.sh", "./run.sh"),
            ("cd /w/shop", "cd /w/shop"),
            ("A=$(git log -1) make", "A=$(git log -1) make"),
            ("cd /w/shop || exit 1", "cd /w/shop || exit 1"),
            ("cargo test --features=a", "cargo test --features=a"),
            ("A=\"never closed", "A=\"never closed"),
            ("", ""),
        ] {
            assert_eq!(bare(command), shown, "{command}");
        }
    }

    #[test]
    fn the_home_folder_is_not_shown() {
        let shown = |text| without_home(text, "/home/ann");
        assert_eq!(shown("ls /home/ann/a \"/home/ann\""), "ls ~/a \"~\"");
        assert_eq!(shown("ls /home/anna/a"), "ls /home/anna/a");
        assert_eq!(without_home("a/b", "/"), "a/b");
    }

    #[test]
    fn a_note_reaches_the_page_whole() {
        let (_dir, store) = project();
        let text = format!("{}\nsecond line", "word ".repeat(100));
        store
            .add_note(&NewNote { kind: "finding".into(), text, author: "codex".into(), ..Default::default() })
            .unwrap();
        let raw = raw(&store).unwrap();
        assert!(raw.contains("word second line|") && !raw.contains('\u{2026}'));
    }

    #[test]
    fn closed_errors_and_old_notes_are_not_shown() {
        let (_dir, store) = project();
        store.upsert_file(&file("a.ts")).unwrap();
        let (error, _) = store
            .record_error(&NewError {
                fingerprint: "f".into(),
                message: "Broken".into(),
                path: Some("a.ts".into()),
                line: None,
                command: "test".into(),
            })
            .unwrap();
        store.close_error(error.id).unwrap();
        let note = |text: &str| NewNote {
            kind: "failed_attempt".into(),
            text: text.into(),
            author: "codex".into(),
            files: vec!["a.ts".into()],
            ..Default::default()
        };
        let old = store.add_note(&note("Old")).unwrap();
        store.note_set_status(old, "stale").unwrap();
        let id = store.add_note(&note("Kept")).unwrap();
        let raw = raw(&store).unwrap();
        assert!(!raw.contains("Broken") && !raw.contains("Old"));
        assert!(raw.contains(&format!("!Failed|0.01|1|X|0|Kept||a.ts|{id}\n")));
    }

    fn shown(store: &Store) -> serde_json::Value {
        let project = Project {
            id: "0123456789abcdef".into(),
            root: store.root.clone(),
            name: "shop".into(),
            last_opened: 0,
        };
        serde_json::to_value(fill(&project, store, Spending::default()).unwrap()).unwrap()
    }

    #[test]
    fn every_open_error_is_failing_and_no_closed_one() {
        let (_dir, store) = project();
        let mut ids = Vec::new();
        for (message, path) in [("Closed", Some("a.ts")), ("In a file", Some("a.ts")), ("Nowhere", None)] {
            let error = NewError {
                fingerprint: message.into(),
                message: message.into(),
                path: path.map(Into::into),
                line: path.map(|_| 7),
                command: "npm test".into(),
            };
            ids.push(store.record_error(&error).unwrap().0.id);
        }
        store.close_error(ids[0]).unwrap();
        let mut failing = shown(&store)["failing"].as_array().unwrap().clone();
        failing.sort_by_key(|error| error["message"].to_string());
        assert_eq!(
            serde_json::Value::from(failing),
            serde_json::json!([
                {"path": "a.ts", "line": 7, "message": "In a file", "command": "npm test"},
                {"path": null, "line": null, "message": "Nowhere", "command": "npm test"},
            ])
        );
        store.close_error(ids[1]).unwrap();
        store.close_error(ids[2]).unwrap();
        assert_eq!(shown(&store)["failing"], serde_json::json!([]));
    }

    #[test]
    fn programs_the_computer_lacks_are_not_failing() {
        let (_dir, store) = project();
        // As older versions saved them.
        for (message, path) in [
            ("(eval):1: command not found: timeout", None),
            ("sh: jest: command not found", None),
            ("error: 'cargo-fmt' is not installed for the toolchain 'stable-aarch64-apple-darwin'.", None),
            ("ModuleNotFoundError: No module named 'missing'", None),
            ("runs: command not found: x", Some("src/shell.rs")),
        ] {
            let error = NewError {
                fingerprint: message.into(),
                message: message.into(),
                path: path.map(Into::into),
                line: None,
                command: "test".into(),
            };
            store.record_error(&error).unwrap();
        }
        let card = shown(&store);
        let failing = card["failing"].as_array().unwrap();
        let mut messages: Vec<_> = failing.iter().map(|error| error["message"].as_str().unwrap()).collect();
        messages.sort_unstable();
        assert_eq!(messages, ["ModuleNotFoundError: No module named 'missing'", "runs: command not found: x"]);
        assert_eq!(store.stats().unwrap().open_errors, 2);
    }

    #[test]
    fn only_an_agent_counts_as_use() {
        let (dir, store) = project();
        std::fs::write(dir.path().join("a.ts"), "export const a = 1;\n").unwrap();
        index::sync(&store, std::time::Duration::from_secs(5)).unwrap();
        store
            .add_note(&NewNote {
                kind: "finding".into(),
                text: "By hand".into(),
                author: "user".into(),
                ..Default::default()
            })
            .unwrap();
        store.add_usage("mcp", "memory_map", 0, 10).unwrap();
        assert_eq!(shown(&store)["used"], serde_json::Value::Null);
        store.touch_session("s", "claude").unwrap();
        assert_eq!(shown(&store)["used"], serde_json::json!({"minutes": 0, "by": "claude"}));
        store.conn.execute("UPDATE sessions SET last_seen = last_seen - 600000", []).unwrap();
        assert_eq!(shown(&store)["used"]["minutes"], 10);
        store.add_usage("mcp:cursor", "memory_map", 0, 10).unwrap();
        assert_eq!(shown(&store)["used"], serde_json::json!({"minutes": 0, "by": "cursor"}));
    }

    #[test]
    fn chats_and_agent_edits() {
        let (_dir, store) = project();
        store.touch_session("s", "claude").unwrap();
        store.touch_session("silent", "codex").unwrap();
        for (kind, body) in [("prompt", "Fix it\nplease"), ("reply", "Done")] {
            store
                .add_event(&NewEvent {
                    session: "s".into(),
                    agent: "claude".into(),
                    kind: kind.into(),
                    body: body.into(),
                    ..Default::default()
                })
                .unwrap();
        }
        store.upsert_file(&file("a.ts")).unwrap();
        store.record_edit("s", "claude", "a.ts", Some("Retries")).unwrap();
        store.record_edit("s", "claude", "ignored.ts", None).unwrap();
        let raw = raw(&store).unwrap();
        assert_eq!(
            raw,
            "a.ts|0.51|2.0 KB|1|C|0|Retries|\n~|0.01|1|C|0|Fix it|Done|a.ts ignored.ts\n"
        );
        store
            .add_event(&NewEvent {
                session: "s".into(),
                agent: "claude".into(),
                kind: "prompt".into(),
                body: "Retry failed uploads".into(),
                ..Default::default()
            })
            .unwrap();
        store.record_edit("s", "claude", "a.ts", Some("+1 -1 lines")).unwrap();
        assert!(super::raw(&store).unwrap().starts_with("a.ts|0.51|2.0 KB|2|C|0|Retry failed uploads|"));
    }

    #[test]
    fn the_shared_map_shows_its_own_words() {
        let (dir, store) = project();
        fs::write(
            dir.path().join("MEMORIE.md"),
            "<!-- a mark\nof two lines -->\n# Shared project map\n\n## About\n\n\n**Shop** sells `tickets`.\n- src: the code\n",
        )
        .unwrap();
        store.upsert_file(&file("MEMORIE.md")).unwrap();
        let raw = raw(&store).unwrap();
        assert!(raw.contains("|About%0A%0AShop sells tickets.%0A- src: the code|"), "{raw}");
        let long = plain(&"one line of words\n".repeat(400));
        assert!(long.chars().count() <= NOTE_CHARS + 2 && long.ends_with("words\n\u{2026}"));
    }

    #[test]
    fn shortened_output_is_not_a_saving() {
        let (_dir, store) = project();
        store.add_usage("s", "condense", 40_000, 800).unwrap();
        assert_eq!(shown(&store)["saved"], serde_json::Value::Null);
    }

    #[test]
    fn what_was_saved_is_measured_apart_and_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let (file, root) = (dir.path().join("saved.json"), dir.path().join("shop"));
        let folder = meter::folder_name(&root);
        let fresh = || -> &'static Mutex<Measured> { Box::leak(Box::default()) };
        let settle = |known: &Mutex<Measured>| {
            for _ in 0..500 {
                if !known.lock().unwrap().busy {
                    return;
                }
                thread::sleep(Duration::from_millis(10));
            }
            panic!("it never ended");
        };

        let figures = Spending { spent: Some(900), saved: Some(-7), parts: Some([1, 2, 0, -10]) };
        let known = fresh();
        let (open, wait) = std::sync::mpsc::channel::<()>();
        let totals = Totals::from([(folder.clone(), figures)]);
        let measure = move || {
            wait.recv().unwrap();
            totals
        };
        // Nothing is known yet, and it does not wait to know.
        assert_eq!(last_known(known, &file, &root, measure), None);
        assert_eq!(last_known(known, &file, &root, || panic!("already on it")), None);
        open.send(()).unwrap();
        settle(known);
        assert_eq!(last_known(known, &file, &root, || panic!("too soon")), Some(figures));
        assert_eq!(last_known(known, &file, &dir.path().join("other"), || panic!("too soon")), None);

        // After a restart the last value is there at once, and one that fails keeps it.
        let known = fresh();
        assert_eq!(last_known(known, &file, &root, || panic!("cannot measure (expected)")), Some(figures));
        settle(known);
        assert_eq!(last_known(known, &file, &root, Totals::new), Some(figures));

        // What 0.1.3 left is shown until it is measured again.
        fs::write(&file, format!("{{\"{folder}\": 41}}")).unwrap();
        let old = Spending { saved: Some(41), ..Spending::default() };
        assert_eq!(last_known(fresh(), &file, &root, || panic!("cannot measure (expected)")), Some(old));
        // So is what a version without the parts left.
        fs::write(&file, format!("{{\"{folder}\": {{\"spent\": 900, \"saved\": 41}}}}")).unwrap();
        let old = Spending { spent: Some(900), ..old };
        assert_eq!(last_known(fresh(), &file, &root, || panic!("cannot measure (expected)")), Some(old));
        fs::write(&file, "damaged").unwrap();
        assert_eq!(last_known(fresh(), &file, &root, || panic!("cannot measure (expected)")), None);
    }

    #[test]
    fn projects_that_share_a_folder_of_chats_claim_nothing() {
        let project = |root: &str| Project { id: root.into(), name: root.into(), root: root.into(), last_opened: 0 };
        let all = [project("/w/my-app"), project("/w/my.app"), project("/w/shop")];
        assert!(shares_chats(Path::new("/w/my-app"), &all) && shares_chats(Path::new("/w/my.app"), &all));
        assert!(!shares_chats(Path::new("/w/shop"), &all));
    }

    #[test]
    fn the_page_knows_who_to_greet() {
        assert!(page_data(&[], "Ada").starts_with("window.MEMORIE_USER = \"Ada\";\n"));
        assert!(page_data(&[], "").starts_with("window.MEMORIE_USER = \"\";\n"));
        assert!(!page_data(&[], "</script>").contains("</script>"));
    }

    #[test]
    fn script_cannot_leave_its_place() {
        assert_eq!(script("</script>\u{2028}"), "\"\\u003c/script>\\u2028\"");
    }

    #[test]
    fn the_page_gets_what_agents_wrote_and_keeps_missing_projects() {
        let (dir, store) = project();
        store.upsert_file(&file("a.ts")).unwrap();
        store
            .set_purpose(&store::NewPurpose {
                subject: "file:a.ts".into(),
                purpose: "Reads".into(),
                author: "cursor".into(),
                ..Default::default()
            })
            .unwrap();
        store.upsert_file(&FileRow { hash: "changed".into(), ..file("a.ts") }).unwrap();
        store
            .set_relation(&store::NewRelation {
                src: "a.ts".into(),
                dst: "b.ts".into(),
                kind: "uses".into(),
                why: "Parses".into(),
                author: "gemini".into(),
            })
            .unwrap();
        store
            .set_flow(&store::NewFlow {
                name: "Read".into(),
                steps: vec![FlowStep { path: "a.ts".into(), does: "Opens".into() }],
                why: None,
                author: "you".into(),
            })
            .unwrap();
        let project = Project {
            id: "0123456789abcdef".into(),
            root: dir.path().join("gone"),
            name: "gone".into(),
            last_opened: 0,
        };
        let card = serde_json::to_value(fill(&project, &store, Spending { spent: Some(90), saved: Some(-5), parts: Some([3, 0, 0, -8]) }).unwrap()).unwrap();
        assert_eq!(card["missing"], true);
        assert_eq!((&card["spent"], &card["saved"]), (&90.into(), &(-5).into()));
        assert_eq!(card["savedBy"], serde_json::json!([3, 0, 0, -8]));
        assert_eq!(
            card["purposes"][0],
            serde_json::json!({"subject": "file:a.ts", "purpose": "Reads", "author": "cursor", "old": true})
        );
        assert_eq!(
            card["relations"][0],
            serde_json::json!({"from": "a.ts", "to": "b.ts", "kind": "uses", "why": "Parses", "author": "gemini"})
        );
        assert_eq!(
            card["flows"][0],
            serde_json::json!({"name": "Read", "steps": [{"path": "a.ts", "does": "Opens"}], "why": null, "author": "you"})
        );
    }
}
