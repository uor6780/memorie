//! Projects that begin by themselves, with real folders and a record of the chat. Each case has a home of its own
//! inside one person's folder, because the environment belongs to the whole process.

use agent::{Agent, handle};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, MutexGuard},
    thread,
    time::Instant,
};
use store::{Store, registry};

static ONE: Mutex<()> = Mutex::new(());
static HOME: LazyLock<tempfile::TempDir> = LazyLock::new(|| tempfile::tempdir().unwrap());

struct World {
    home: PathBuf,
    _turn: MutexGuard<'static, ()>,
}

impl World {
    fn new() -> Self {
        let turn = ONE.lock().unwrap_or_else(|broken| broken.into_inner());
        let home = fs::canonicalize(HOME.path()).unwrap();
        for old in fs::read_dir(&home).unwrap().flatten() {
            if old.path().is_dir() { fs::remove_dir_all(old.path()).unwrap() } else { fs::remove_file(old.path()).unwrap() }
        }
        // SAFETY: one test at a time, and none leaves a thread behind.
        unsafe {
            env::set_var("HOME", &home);
            env::set_var("MEMORIE_HOME", home.join(".data"));
            env::remove_var("CLAUDE_PROJECT_DIR");
            env::remove_var("MEMORIE_KEEPER");
        }
        Self { home, _turn: turn }
    }

    fn folder(&self, name: &str) -> PathBuf {
        let folder = self.home.join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn chat(&self, id: &str, folder: &Path) -> Chat {
        let record = self.folder(".records").join(format!("{id}.jsonl"));
        Chat { id: id.to_owned(), folder: folder.to_owned(), record }
    }
}

#[derive(Clone)]
struct Chat {
    id: String,
    folder: PathBuf,
    record: PathBuf,
}

impl Chat {
    fn send(&self, event: &str, mut fields: Value) -> String {
        fields["hook_event_name"] = event.into();
        fields["session_id"] = self.id.as_str().into();
        fields["cwd"] = self.folder.to_str().unwrap().into();
        fields["transcript_path"] = self.record.to_str().unwrap().into();
        // Before a compaction the answer is plain words.
        let answer: Value = serde_json::from_str(&handle(Agent::Claude, &fields.to_string()).unwrap()).unwrap_or_default();
        answer["hookSpecificOutput"]["additionalContext"].as_str().unwrap_or_default().to_owned()
    }

    fn record(&self, kind: &str, text: &str) {
        let line = json!({"type": kind, "cwd": self.folder, "timestamp": at(), "message": {"content": [{"type": "text", "text": text}]}});
        let before = fs::read_to_string(&self.record).unwrap_or_default();
        fs::write(&self.record, format!("{before}{line}\n")).unwrap();
    }

    fn start(&self) -> String {
        self.send("SessionStart", json!({"source": "startup"}))
    }

    fn ask(&self, prompt: &str) -> String {
        let answer = self.send("UserPromptSubmit", json!({"prompt": prompt}));
        self.record("user", prompt);
        answer
    }

    fn write(&self, file: &Path, text: &str) -> String {
        let fields = json!({"tool_name": "Write", "tool_input": {"file_path": file, "content": text}, "tool_response": {}});
        self.send("PreToolUse", fields.clone());
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
        self.send("PostToolUse", fields)
    }

    fn ran(&self, command: &str) -> String {
        self.send("PostToolUse", json!({"tool_name": "Bash", "tool_input": {"command": command},
            "tool_response": {"stdout": "", "stderr": "", "interrupted": false}}))
    }

    fn stop(&self, reply: &str) {
        self.record("assistant", reply);
        self.send("Stop", json!({"last_assistant_message": reply}));
    }
}

/// Now, as the records of the agents write it.
fn at() -> String {
    let store = rusqlite::Connection::open_in_memory().unwrap();
    store.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')", [], |row| row.get(0)).unwrap()
}

fn texts(root: &Path, session: &str) -> Vec<String> {
    said(root, session).into_iter().map(|(_, text)| text).collect()
}

/// What the files in `chats/` say.
fn links(world: &World) -> Vec<String> {
    let files = fs::read_dir(world.home.join(".data/chats")).into_iter().flatten().flatten();
    files.map(|file| fs::read_to_string(file.path()).unwrap()).collect()
}

fn listed() -> Vec<PathBuf> {
    let mut roots: Vec<_> = registry::list().unwrap().into_iter().map(|project| project.root).collect();
    roots.sort();
    roots
}

fn said(root: &Path, session: &str) -> Vec<(String, String)> {
    let store = Store::open(root).unwrap();
    let mut query = store.conn.prepare("SELECT kind, body FROM events WHERE session = ?1 AND kind IN ('prompt', 'reply') ORDER BY id").unwrap();
    query.query_map([session], |row| Ok((row.get(0)?, row.get(1)?))).unwrap().map(Result::unwrap).collect()
}

fn page(root: &Path) -> String {
    fs::read_to_string(root.join("MEMORIE.md")).unwrap()
}

const FORM: &str = "<!-- memorie:page v1 -->\n# Shop\n\n## About\n\nA shop for tea. It is for people who like tea.\n";

#[test]
fn an_empty_folder_begins_with_its_page() {
    let world = World::new();
    let root = world.folder("Documents/shop");
    let chat = world.chat("a", &root);
    let start = chat.start();
    assert!(start.contains("Memorie is at work here") && start.chars().count() < 700);
    let first = chat.ask("What is a landing page?");
    assert!(first.contains("new project") && first.contains("MEMORIE.md") && first.contains("## About"), "{first}");
    chat.stop("A page to land on");
    assert_eq!(chat.ask("Build me one, in green"), "", "said once");
    assert!(!world.home.join(".data").exists(), "a question leaves nothing");

    let told = chat.write(&root.join("MEMORIE.md"), FORM);
    assert!(!told.contains("has just written it"), "{told}");
    assert_eq!(listed(), std::slice::from_ref(&root));
    let kept = [("prompt", "What is a landing page?"), ("reply", "A page to land on"), ("prompt", "Build me one, in green")];
    assert_eq!(said(&root, "a"), kept.map(|(kind, text)| (kind.to_owned(), text.to_owned())));
    chat.write(&root.join("index.html"), "<h1>Tea</h1>\n");
    chat.stop("Done");
    let text = page(&root);
    assert!(text.starts_with(FORM) && text.contains("## Carrying on"), "{text}");
    assert_eq!(said(&root, "a").len(), 4);
    assert_eq!(Store::open(&root).unwrap().purpose("project").unwrap().unwrap().purpose, "A shop for tea");

    // Nothing changed, so nothing is written; `git init` keeps the memory.
    let before = fs::metadata(root.join("MEMORIE.md")).unwrap().modified().unwrap();
    chat.stop("Still done");
    assert_eq!(fs::metadata(root.join("MEMORIE.md")).unwrap().modified().unwrap(), before);
    fs::create_dir_all(root.join(".git/refs/heads")).unwrap();
    let next = world.chat("b", &root);
    assert!(next.start().contains("Build me one, in green"));
    assert_eq!(listed(), [root]);
}

#[test]
fn a_first_file_without_the_page_gets_one() {
    let world = World::new();
    for (id, has_git) in [("a", false), ("b", true)] {
        let root = world.folder(&format!("work-{id}"));
        fs::create_dir(root.join(".claude")).unwrap();
        fs::write(root.join(".claude/.cc-writes"), "x").unwrap();
        if has_git {
            assert!(std::process::Command::new("git").args(["init", "-q"]).current_dir(&root).status().unwrap().success());
        }
        let chat = world.chat(id, &root);
        chat.start();
        assert!(chat.ask("Build a shop").contains("This is a new project"));
        let told = chat.write(&root.join("index.html"), "<h1>Tea</h1>\n");
        assert!(told.contains("Memorie has just written it") && !told.contains("memory_learn"), "{told}");
        assert!(page(&root).contains("## About\n\nNot written yet"));
        // What the agent writes there stays, whatever happens to the rest.
        let text = page(&root).replace("Not written yet: two or three sentences on what this project is, who it is for and how it is used.", "Tea, sold <b>well</b>.\n\n## Rules\n\nBe kind.");
        fs::write(root.join("MEMORIE.md"), &text).unwrap();
        let store = Store::open(&root).unwrap();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("src/a.js"), "let a = 1\n").unwrap();
        store.set_purpose(&store::NewPurpose { subject: "folder:src".into(), purpose: "The till".into(), author: "claude".into(), ..Default::default() }).unwrap();
        chat.stop("Done");
        assert!(page(&root).contains("Be kind.") && page(&root).contains("- `src/`: The till"), "{}", page(&root));
        // The person deletes it: it does not come back.
        fs::remove_file(root.join("MEMORIE.md")).unwrap();
        chat.write(&root.join("b.html"), "x\n");
        chat.stop("Done");
        let later = world.chat("later", &root).ask("Go on");
        assert!(!later.contains("memorie page") && !later.contains("new project."), "{later}");
        assert!(!root.join("MEMORIE.md").exists());
    }
}

#[test]
fn a_page_with_old_files_is_only_offered_once() {
    let world = World::new();
    let root = world.folder("notes");
    fs::write(root.join("old.txt"), "old\n").unwrap();
    let past = std::time::SystemTime::now() - std::time::Duration::from_secs(5_000);
    fs::File::options().write(true).open(root.join("old.txt")).unwrap().set_times(fs::FileTimes::new().set_modified(past)).unwrap();
    let chat = world.chat("a", &root);
    chat.start();
    assert_eq!(chat.ask("What does this say?"), "");
    chat.ran("cat old.txt");
    assert!(listed().is_empty());
    thread::sleep(std::time::Duration::from_millis(1_100));
    chat.ran("python3 make.py");
    assert!(listed().is_empty(), "the command changed nothing");
    // The files are older than the chat.
    fs::File::create(&chat.record).unwrap();
    fs::write(root.join("new.txt"), "new\n").unwrap();
    assert!(!chat.ran("python3 make.py > new.txt").contains("new project") || cfg!(not(target_os = "macos")));
    assert_eq!(listed(), std::slice::from_ref(&root));
    chat.stop("Made");

    let next = world.chat("b", &root);
    assert!(next.ask("Go on").contains("memorie page --no"));
    next.stop("Done. I recommend a page, MEMORIE.md: shall I make it?");
    assert!(!world.chat("c", &root).ask("And on").contains("memorie page"));
    share::decline_page(&root).unwrap();
    assert!(!share::page::exists(&root));
    assert_eq!(share::create_page(&root).unwrap(), ["MEMORIE.md"]);
    assert!(share::create_page(&root).unwrap().is_empty());
}

#[test]
fn the_offer_comes_back_until_an_answer_makes_it() {
    let world = World::new();
    let project = |name: &str| {
        let root = world.folder(name);
        fs::create_dir_all(root.join(".git/refs/heads")).unwrap();
        fs::write(root.join(".git/refs/heads/main"), "x").unwrap();
        fs::write(root.join("old.js"), "old\n").unwrap();
        root
    };
    let is_offer = |text: &str| text.contains("memorie page --no");
    let root = project("shop");
    let chat = world.chat("a", &root);
    assert!(is_offer(&chat.ask("Add a till")));
    assert!(is_offer(&chat.write(&root.join("a.js"), "x\n")), "beside the change");
    assert!(!is_offer(&chat.write(&root.join("b.js"), "x\n")), "once for each request");
    chat.stop("The till is there");
    assert!(is_offer(&chat.ask("And a door")));
    assert!(!is_offer(&chat.write(&root.join("c.js"), "x\n")), "three in all");
    chat.stop("The door is there");
    assert!(!is_offer(&chat.ask("And a roof")) && !is_offer(&world.chat("b", &root).ask("And a wall")));

    // Once an answer has made it, a yes in a shell that cannot run `memorie page` is a page the agent writes itself.
    let root = project("inn");
    let chat = world.chat("c", &root);
    assert!(is_offer(&chat.ask("Add a bed")));
    chat.stop("There is a bed. May I add MEMORIE.md?");
    assert!(!is_offer(&chat.ask("Yes")));
    assert!(agent::by_hand().contains("## About") && !agent::by_hand().contains("--no"));
    let told = chat.write(&root.join("MEMORIE.md"), FORM);
    assert!(!is_offer(&told) && !told.contains("has just written"), "{told}");
    chat.stop("Written");
    assert!(page(&root).starts_with(FORM) && page(&root).contains("## Carrying on"), "{}", page(&root));
}

#[test]
fn a_general_folder_gives_each_project_its_own() {
    let world = World::new();
    let documents = world.folder("Documents");
    fs::write(documents.join("letter.txt"), "Dear all\n").unwrap();
    for (id, open) in [("home", world.home.clone()), ("documents", documents.clone())] {
        let chat = world.chat(id, &open);
        assert!(chat.start().contains("Memorie is at work"));
        assert!(chat.ask("Build a shop").contains("a folder of its own"));
        chat.write(&open.join("loose.txt"), "x");
        chat.write(&world.home.join(".config/tool/a.toml"), "x");
        chat.write(&world.home.join("Library/x/a.toml"), "x");
        assert!(!listed().contains(&open));
        let root = documents.join(format!("shop-{id}"));
        chat.write(&root.join("src/index.html"), "<h1>Tea</h1>\n");
        assert!(listed().contains(&root), "{:?}", listed());
        assert!(root.join("MEMORIE.md").is_file());
        chat.stop("Done");
        chat.ask("Now in green");
        let words: Vec<_> = said(&root, id).into_iter().map(|(_, text)| text).collect();
        assert_eq!(words, ["Build a shop", "Done", "Now in green"]);
    }
    assert_eq!(listed().len(), 2);
    // From the shell, and in a folder where the person keeps projects.
    let chat = world.chat("shell", &world.home);
    chat.start();
    chat.ask("Build a blog");
    let blog = world.folder("Projects/my blog");
    fs::write(blog.join("a.md"), "# Blog\n").unwrap();
    chat.ran("mkdir -p ~/Projects/'my blog' && cd \"$HOME/Projects/my blog\" && printf '# Blog' > a.md");
    assert!(listed().contains(&blog), "{:?}", listed());
    assert!(blog.join("MEMORIE.md").is_file());
    assert!(!documents.join("MEMORIE.md").exists() && !world.home.join("MEMORIE.md").exists());
}

#[test]
fn known_and_forgotten_projects_stay_what_they_are() {
    let world = World::new();
    let root = world.folder("shop");
    registry::touch(&root).unwrap();
    let deep = world.folder("shop/src/deep");
    let chat = world.chat("a", &deep);
    chat.ask("Build it");
    chat.write(&deep.join("a.js"), "x\n");
    assert_eq!(listed(), std::slice::from_ref(&root));

    registry::remove(&store::project_id(&root)).unwrap();
    for folder in [&root, &deep] {
        let chat = world.chat("b", folder);
        assert_eq!(chat.start() + &chat.ask("Go on") + &chat.write(&folder.join("b.js"), "x\n"), "");
    }
    assert!(listed().is_empty());
}

#[test]
fn somebody_elses_page_is_never_touched() {
    let world = World::new();
    let root = world.folder("shop");
    fs::write(root.join("MEMORIE.md"), "# My memories\n").unwrap();
    let chat = world.chat("a", &root);
    assert!(!chat.ask("Build it").contains("MEMORIE.md"));
    chat.write(&root.join("a.js"), "x\n");
    chat.stop("Done");
    assert_eq!(page(&root), "# My memories\n");
    assert!(share::create_page(&root).is_err());
}

#[test]
fn two_chats_at_once_make_one_project() {
    let world = World::new();
    let root = world.folder("shop");
    let chats = ["a", "b"].map(|id| world.chat(id, &root));
    for chat in &chats {
        chat.ask(&format!("Build part {}", chat.id));
    }
    thread::scope(|scope| {
        for chat in &chats {
            let file = root.join(format!("{}.js", chat.id));
            scope.spawn(move || chat.write(&file, "x\n"));
        }
    });
    assert_eq!(listed(), std::slice::from_ref(&root));
    assert_eq!(page(&root).matches("## About").count(), 1);
    for chat in &chats {
        assert_eq!(said(&root, &chat.id), [("prompt".to_owned(), format!("Build part {}", chat.id))]);
    }
}

#[test]
#[cfg(unix)]
fn links_and_closed_folders_are_harmless() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let world = World::new();
    let real = world.folder("Documents/shop");
    let link = world.home.join("link");
    symlink(&real, &link).unwrap();
    let chat = world.chat("a", &link);
    assert!(chat.ask("Build it").contains("new project"));
    chat.write(&link.join("a.js"), "x\n");
    assert_eq!(listed(), std::slice::from_ref(&real));

    let closed = world.folder("closed");
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o555)).unwrap();
    let chat = world.chat("b", &closed);
    chat.ask("Build it");
    let call = json!({"tool_name": "Bash", "tool_input": {"command": "touch a.js"}, "error": "Permission denied"});
    assert_eq!(chat.send("PostToolUseFailure", call), "");
    chat.ran("touch a.js || true");
    assert_eq!(listed(), [real]);
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn pages_can_be_turned_off() {
    let world = World::new();
    share::set_pages(false).unwrap();
    let root = world.folder("shop");
    let chat = world.chat("a", &root);
    assert_eq!(chat.ask("Build it"), "");
    assert!(!chat.write(&root.join("a.js"), "x\n").contains("MEMORIE.md"));
    assert!(!root.join("MEMORIE.md").exists() && share::create_page(&root).is_err());
    share::set_pages(true).unwrap();
    assert!(share::create_page(&root).is_ok());
}

#[test]
fn a_project_made_beside_the_open_one_gets_its_own_memory() {
    let world = World::new();
    let control = world.folder("control");
    fs::write(control.join("CLAUDE.md"), "Each project has a folder of its own\n").unwrap();
    git(&control, &["init", "-q"]);
    registry::touch(&control).unwrap();
    let chat = world.chat("a", &control);
    chat.start();
    chat.ask("Build a shop in its own folder");

    let shop = world.home.join("Projects/shop");
    chat.ran("ls ../Projects; cat CLAUDE.md");
    assert_eq!(listed(), std::slice::from_ref(&control));
    fs::create_dir_all(&shop).unwrap();
    git(&shop, &["init", "-q"]);
    chat.ran("mkdir -p ../Projects/shop && git -C ../Projects/shop init");
    let told = chat.write(&shop.join("index.html"), "<h1>Tea</h1>\n");
    assert!(told.contains("Memorie has just written it") && told.contains(shop.to_str().unwrap()), "{told}");
    assert!(page(&shop).contains("## About"));
    assert_eq!(chat.write(&shop.join("src/till.js"), "let a = 1\n"), "", "said once");
    let store = Store::open(&shop).unwrap();
    store.set_purpose(&store::NewPurpose { subject: "folder:src".into(), purpose: "The till".into(), author: "claude".into(), ..Default::default() }).unwrap();
    chat.stop("Done");
    assert!(page(&shop).contains("- `src/`: The till"), "{}", page(&shop));
    let files = store.files().unwrap();
    assert!(files.iter().any(|file| file.path == "src/till.js"));
    // The words and the chat stay where it was opened.
    assert!(texts(&shop, "a").is_empty() && links(&world).is_empty());
    assert_eq!(texts(&control, "a"), ["Build a shop in its own folder", "Done"]);

    // From the shell, committed and pushed in the same command, with the page of the agent in the next one.
    for (name, by_agent) in [("blog", false), ("wiki", true)] {
        let root = world.folder(&format!("Projects/{name}"));
        git(&root, &["init", "-q"]);
        fs::write(root.join("a.md"), "# Hello\n").unwrap();
        if by_agent {
            fs::write(root.join("MEMORIE.md"), FORM).unwrap();
        }
        git(&root, &["add", "."]);
        git(&root, &["-c", "user.name=t", "-c", "user.email=t@t.invalid", "commit", "-qm", "First"]);
        git(&root, &["remote", "add", "origin", "https://example.invalid/a.git"]);
        let told = chat.ran(&format!("mkdir -p ../Projects/{name} && cd ../Projects/{name} && git init && cat > a.md && git commit -am First"));
        assert_eq!(told.contains("Memorie has just written it"), !by_agent, "{told}");
        assert!(listed().contains(&root) && root.join("MEMORIE.md").is_file());
        chat.stop("Done");
        assert_eq!(page(&root).starts_with(FORM), by_agent);
    }
    let mut left: Vec<_> = fs::read_dir(&control).unwrap().map(|item| item.unwrap().file_name()).collect();
    left.sort();
    assert_eq!(left, [".git", "CLAUDE.md"]);
}

#[test]
fn a_subagent_makes_a_project_beside_too() {
    let world = World::new();
    let control = world.folder("control");
    registry::touch(&control).unwrap();
    let chat = world.chat("a", &control);
    chat.ask("Build a shop");
    let shop = world.folder("Projects/shop");
    fs::write(shop.join("a.js"), "x\n").unwrap();
    let call = json!({"tool_name": "Write", "agent_id": "sub", "tool_input": {"file_path": shop.join("a.js"), "content": "x\n"}, "tool_response": {}});
    assert_eq!(chat.send("PostToolUse", call), "");
    assert!(listed().contains(&shop) && shop.join("MEMORIE.md").is_file());
}

#[test]
fn projects_beside_that_were_there_stay_what_they_are() {
    let world = World::new();
    let control = world.folder("control");
    registry::touch(&control).unwrap();
    let old = world.folder("Projects/old");
    fs::write(old.join("a.js"), "x\n").unwrap();
    git(&old, &["init", "-q"]);
    git(&old, &["add", "."]);
    git(&old, &["-c", "user.name=t", "-c", "user.email=t@t.invalid", "commit", "-qm", "First"]);
    let tree = world.home.join("Projects/tree");
    git(&old, &["worktree", "add", "-q", tree.to_str().unwrap()]);
    let clone = world.home.join("Projects/clone");
    let gone = world.folder("Projects/gone");
    registry::touch(&gone).unwrap();
    registry::remove(&store::project_id(&gone)).unwrap();
    thread::sleep(std::time::Duration::from_millis(1_500));

    let chat = world.chat("a", &control);
    chat.ask("Fix the others");
    git(&control, &["clone", "-q", old.to_str().unwrap(), clone.to_str().unwrap()]);
    for root in [&old, &clone, &gone, &tree] {
        chat.ran(&format!("cat {}/a.js", root.display()));
        assert_eq!(listed(), std::slice::from_ref(&control));
    }
    for root in [&old, &clone, &gone, &tree] {
        assert_eq!(chat.write(&root.join("b.js"), "x\n"), "", "{}", root.display());
    }
    chat.stop("Done");
    assert_eq!(listed(), [clone.clone(), old.clone(), control.clone()].into_iter().collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>());
    for root in [&old, &clone, &gone, &tree] {
        assert!(!root.join("MEMORIE.md").exists(), "{}", root.display());
    }

    share::set_pages(false).unwrap();
    let quiet = world.home.join("Projects/quiet");
    assert_eq!(chat.write(&quiet.join("a.js"), "x\n"), "");
    chat.stop("Done");
    assert!(listed().contains(&quiet) && !quiet.join("MEMORIE.md").exists());
}

fn git(folder: &Path, args: &[&str]) {
    assert!(std::process::Command::new("git").args(args).current_dir(folder).status().unwrap().success());
}

#[test]
fn words_of_one_project_never_reach_another() {
    let world = World::new();
    let (first, second) = (world.folder("first"), world.folder("second"));
    for root in [&first, &second] {
        fs::create_dir(root.join(".git")).unwrap();
        registry::touch(root).unwrap();
    }
    let mut chat = world.chat("a", &first);
    chat.start();
    chat.ask("The secret plan of the first");
    chat.folder = second.clone();
    chat.write(&second.join("a.js"), "x\n");
    assert!(texts(&second, "a").is_empty(), "{:?}", texts(&second, "a"));
    chat.stop("Done there");
    assert_eq!(texts(&second, "a"), ["Done there"]);
    chat.ask("Now in the second");
    chat.write(&second.join("b.js"), "x\n");
    chat.stop("Done again");
    assert_eq!(texts(&second, "a"), ["Done there", "Now in the second", "Done again"]);
    assert_eq!(texts(&first, "a"), ["The secret plan of the first"]);

    // The same for Codex, whose record says the folder apart from the words.
    let record = world.home.join(".records/codex.jsonl");
    let line = |kind: &str, payload: Value| json!({"type": kind, "timestamp": at(), "payload": payload}).to_string();
    let lines = [
        line("session_meta", json!({"id": "c", "cwd": first})),
        line("event_msg", json!({"type": "user_message", "message": "The secret plan of the first"})),
    ];
    fs::write(&record, lines.join("\n")).unwrap();
    let call = json!({"hook_event_name": "PostToolUse", "session_id": "c", "cwd": second, "transcript_path": record,
        "tool_name": "Bash", "tool_input": {"command": "ls"}, "tool_response": "a.js"});
    handle(Agent::Codex, &call.to_string()).unwrap();
    assert!(texts(&second, "c").is_empty(), "{:?}", texts(&second, "c"));

    // One opened outside brings what it said to the project it begins, and to one from before only the request at work.
    thread::sleep(std::time::Duration::from_millis(1_500));
    let chat = world.chat("d", &world.home);
    chat.ask("Tell me about tea");
    chat.stop("It is a leaf");
    chat.ask("Fix the second");
    chat.write(&second.join("c.js"), "x\n");
    assert_eq!(texts(&second, "d"), ["Fix the second"]);
    let shop = world.home.join("Documents/shop");
    chat.stop("Fixed");
    chat.ask("Build a shop");
    chat.write(&shop.join("a.js"), "x\n");
    chat.stop("Built");
    assert_eq!(texts(&shop, "d"), ["Build a shop", "Built"]);
}

/// Everything the memory of a project holds of what was said and done.
fn all(root: &Path) -> String {
    let store = Store::open(root).unwrap();
    let mut query = store.conn.prepare("SELECT title || char(10) || body FROM events ORDER BY id").unwrap();
    query.query_map([], |row| row.get::<_, String>(0)).unwrap().map(|text| text.unwrap() + "\n").collect()
}

#[test]
fn a_chat_that_goes_to_and_fro_leaves_each_project_its_own_words() {
    for is_told in [false, true] {
        let world = World::new();
        let roots = [world.folder("first"), world.folder("second")];
        for root in &roots {
            fs::create_dir(root.join(".git")).unwrap();
            registry::touch(root).unwrap();
        }
        let mut chat = world.chat("a", &roots[0]);
        // Words that no hook tells, as only the record has them.
        let unheard = |chat: &Chat, name: &str| {
            let line = |kind: &str, more: Value| {
                let mut line = json!({"type": kind, "cwd": chat.folder, "timestamp": at()});
                line.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
                line.to_string() + "\n"
            };
            let call = |id: &str, tool: &str, input: Value| {
                line("assistant", json!({"message": {"content": [{"type": "tool_use", "id": id, "name": tool, "input": input}]}}))
            };
            let queued = json!({"type": "queued_command", "commandMode": "prompt", "origin": {"kind": "human"}, "prompt": format!("{name} queued")});
            let result = json!([{"type": "tool_result", "tool_use_id": format!("{name}-q"), "content": "ok"}]);
            let done = json!([{"type": "tool_result", "tool_use_id": format!("{name}-b"), "content": "ok"}]);
            let text = line("attachment", json!({"attachment": queued}))
                + &call(&format!("{name}-q"), "AskUserQuestion", json!({}))
                + &line("user", json!({"toolUseResult": {"answers": {"Which?": format!("{name} answer")}}, "message": {"content": result}}))
                + &call(&format!("{name}-b"), "Bash", json!({"command": format!("make {name}-step")}))
                + &line("user", json!({"message": {"content": done}}))
                + &call(&format!("{name}-t"), "TodoWrite", json!({"todos": [{"content": format!("{name} todo"), "status": "pending"}]}));
            let before = fs::read_to_string(&chat.record).unwrap_or_default();
            fs::write(&chat.record, before + &text).unwrap();
            chat.record("assistant", &format!("{name} last words"));
        };
        // Where a line was written is not known: it goes nowhere.
        fs::write(&chat.record, json!({"type": "user", "timestamp": at(), "message": {"content": "NOWHERE"}}).to_string() + "\n").unwrap();
        for (turn, at) in [0, 1, 0, 1, 0].into_iter().enumerate() {
            chat.folder = roots[at].clone();
            if is_told {
                // SAFETY: one test at a time, and none leaves a thread behind.
                unsafe { env::set_var("CLAUDE_PROJECT_DIR", &chat.folder) };
            }
            let name = ["FIRST", "SECOND"][at];
            chat.ask(&format!("{name} asked {turn}"));
            unheard(&chat, name);
            chat.write(&chat.folder.join("a.js"), &format!("{turn}\n"));
            chat.send("PreCompact", json!({"trigger": "auto"}));
            // Two turns are closed in the middle, and a new chat finds them.
            if turn < 2 { world.chat(&format!("new-{turn}"), &chat.folder).start(); } else { chat.stop(&format!("{name} replied {turn}")); }
        }
        // Closed in the middle after its last turn elsewhere.
        chat.ask("FIRST again");
        chat.folder = roots[1].clone();
        unheard(&chat, "SECOND");
        chat.folder = roots[0].clone();
        if is_told {
            // The chat belongs to the first, and only its shell is in the second.
            chat.send("PreCompact", json!({"trigger": "auto"}));
        }
        world.chat("last", &roots[0]).start();
        chat.stop("FIRST replied");
        for (at, own, other) in [(0, "FIRST", "SECOND"), (1, "SECOND", "FIRST")] {
            let text = all(&roots[at]);
            assert!(!text.contains(other) && !text.contains("NOWHERE"), "{is_told} {own}: {text}");
            for kept in ["queued", "answer", "todo", "last words"] {
                assert!(text.contains(&format!("{own} {kept}")), "{is_told} {own} {kept}: {text}");
            }
            assert!(text.contains(&format!("make {own}-step")), "{text}");
        }
        // SAFETY: as above.
        unsafe { env::remove_var("CLAUDE_PROJECT_DIR") };
    }
}

#[test]
fn a_project_reached_late_hears_only_what_was_said_for_it() {
    for is_told in [false, true] {
        let world = World::new();
        let (first, second) = (world.folder("first"), world.folder("second"));
        for root in [&first, &second] {
            fs::create_dir(root.join(".git")).unwrap();
            registry::touch(root).unwrap();
        }
        // The first project gets its memory only when the chat is back in it.
        let mut chat = world.chat("a", &first);
        chat.record("user", "FIRST wish");
        for (folder, words) in [(&second, "SECOND wish"), (&world.home, "OUTSIDE wish"), (&first, "FIRST again")] {
            chat.folder = folder.clone();
            chat.record("user", words);
        }
        if is_told {
            // SAFETY: one test at a time, and none leaves a thread behind.
            unsafe { env::set_var("CLAUDE_PROJECT_DIR", &first) };
        }
        chat.write(&first.join("a.js"), "x\n");
        assert_eq!(texts(&first, "a"), ["FIRST wish", "FIRST again"], "{is_told}");
        // SAFETY: as above.
        unsafe { env::remove_var("CLAUDE_PROJECT_DIR") };

        // The request at work belongs to another project: the one before it is not taken in its place.
        let mut chat = world.chat("b", &world.home);
        chat.record("user", "OUTSIDE wish");
        chat.folder = first.clone();
        chat.record("user", "FIRST wish");
        chat.folder = second.clone();
        chat.write(&second.join("b.js"), "x\n");
        assert!(texts(&second, "b").is_empty(), "{:?}", texts(&second, "b"));
    }
}

#[test]
fn the_folder_of_a_chat_is_kept_no_longer_than_its_project() {
    let world = World::new();
    let shop = world.home.join("Documents/shop");
    let chat = world.chat("a", &world.home);
    chat.ask("Build a shop");
    chat.write(&shop.join("a.js"), "x\n");
    assert_eq!(links(&world), [shop.to_str().unwrap()]);
    registry::remove(&store::project_id(&shop)).unwrap();
    assert!(links(&world).iter().all(String::is_empty), "{:?}", links(&world));
    // What was said for the forgotten project does not go to the next one either, nor does its path come back.
    fs::create_dir(shop.join(".git")).unwrap();
    chat.write(&shop.join("b.js"), "x\n");
    assert!(links(&world).iter().all(String::is_empty), "{:?}", links(&world));
    chat.stop("Built");
    chat.ask("Build a blog");
    let blog = world.home.join("Documents/blog");
    chat.write(&blog.join("a.js"), "x\n");
    chat.stop("Written");
    assert_eq!(texts(&blog, "a"), ["Build a blog", "Written"]);
}

#[test]
#[ignore = "prints how long the hooks take"]
fn timing() {
    let world = World::new();
    let old = world.folder("old");
    for number in 0..3_000 {
        fs::write(old.join(format!("{number}.txt")), "old\n").unwrap();
    }
    let known = world.folder("known");
    registry::touch(&known).unwrap();
    share::create_page(&known).unwrap();
    let middle = |name: &str, work: &mut dyn FnMut()| {
        let mut times: Vec<_> = (0..31).map(|_| { let start = Instant::now(); work(); start.elapsed() }).collect();
        times.sort();
        println!("{name}: {:?} (worst {:?})", times[15], times[30]);
    };
    for (name, folder) in [("home", &world.home), ("old folder", &old), ("known", &known)] {
        let chat = world.chat(name, folder);
        chat.ask("hello");
        middle(&format!("{name}, prompt"), &mut || drop(chat.send("UserPromptSubmit", json!({"prompt": "hello"}))));
        middle(&format!("{name}, looking command"), &mut || drop(chat.ran("ls")));
        if name != "old folder" {
            middle(&format!("{name}, other command"), &mut || drop(chat.ran("make")));
        }
        middle(&format!("{name}, end"), &mut || drop(chat.send("Stop", json!({"last_assistant_message": "x"}))));
    }
}
