use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};
use store::Store;

/// Only a failure waits this long, so a busy computer gets the time it needs.
const PATIENCE: Duration = Duration::from_secs(60);
/// The watcher reads the files after this long without a change.
const QUIET: Duration = Duration::from_millis(120);

struct Live {
    store: Store,
    reports: Receiver<index::SyncReport>,
    watcher: Option<watch::Watcher>,
    root: PathBuf,
    _dir: tempfile::TempDir,
}

/// Every step runs in one test because MEMORIE_HOME belongs to the whole process.
fn open(files: usize) -> Live {
    let dir = tempfile::tempdir().unwrap();
    // SAFETY: no other thread of this test reads the environment yet.
    unsafe { std::env::set_var("MEMORIE_HOME", dir.path().join("home")) };
    let root = dir.path().join("project");
    for at in 0..files {
        write(&root.join(format!("f{}/n{at}.md", at / 300)), &format!("file number {at}\n"));
    }
    write(&root.join("a.md"), "alpha\n");
    let store = Store::open(&root).unwrap();
    index::sync(&store, Duration::from_secs(60)).unwrap();
    let (sender, reports) = channel();
    let watcher = watch::start(&root, move |report| {
        let _ = sender.send(report.clone());
    })
    .unwrap();
    while reports.recv_timeout(Duration::from_millis(500)).is_ok() {}
    Live { root: store.root.clone(), store, reports, watcher: Some(watcher), _dir: dir }
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

impl Live {
    fn right(&self, what: &str, done: impl Fn(&Store) -> bool) {
        let started = Instant::now();
        while !done(&self.store) {
            assert!(started.elapsed() < PATIENCE, "{what} never arrived");
            std::thread::sleep(Duration::from_millis(3));
        }
        println!("{what}: {} ms", started.elapsed().as_millis());
    }

    fn has(&self, path: &str) -> bool {
        self.store.file(path).unwrap().is_some()
    }

    /// Waits until the watcher has nothing more to say.
    fn settle(&self) {
        while self.reports.recv_timeout(Duration::from_millis(500)).is_ok() {}
    }

    /// The notices of one change. They come a moment after the files do.
    fn notices(&self) -> Vec<store::Notice> {
        let started = Instant::now();
        while self.store.notices_pending().unwrap().is_empty() {
            assert!(started.elapsed() < PATIENCE, "no notice arrived");
            std::thread::sleep(Duration::from_millis(3));
        }
        self.pending()
    }

    /// The notices of `files` changes made together: a few at most, however slowly the computer makes them.
    fn grouped(&self, files: usize, names: impl Fn(&store::Notice) -> usize) {
        let (started, mut notices, mut told) = (Instant::now(), 0, 0);
        while told < files {
            assert!(started.elapsed() < PATIENCE, "only {told} of {files} files were told");
            let new = self.pending();
            notices += new.len();
            told += new.iter().map(&names).sum::<usize>();
        }
        assert!(told == files && notices <= 10, "{notices} notices for {told} files");
    }

    fn pending(&self) -> Vec<store::Notice> {
        std::thread::sleep(Duration::from_millis(300));
        let notices = self.store.notices_pending().unwrap();
        notices.iter().for_each(|notice| assert!(self.store.notice_seen(notice.id).unwrap()));
        notices
    }

    fn git(&self, args: &[&str]) {
        let done = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(&self.root)
            .output()
            .unwrap();
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    }
}

#[test]
fn follows_real_files() {
    let mut live = open(2_000);
    let file = live.root.join("a.md");

    fs::remove_file(&file).unwrap();
    live.right("delete", |store| store.file("a.md").unwrap().is_none());
    assert_eq!(live.notices()[0].removed, ["a.md"]);
    write(&file, "alpha\n");
    live.right("recreate", |store| store.file("a.md").unwrap().is_some());
    assert_eq!(live.notices()[0].restored, ["a.md"]);

    let mut was_quick = true;
    for round in 0..5 {
        live.settle();
        let started = Instant::now();
        write(&live.root.join("a.md.tmp1"), &format!("saved {round}\n"));
        fs::remove_file(&file).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        fs::rename(live.root.join("a.md.tmp1"), &file).unwrap();
        // A slower save than this is seen as what it was: a deletion and a new file.
        was_quick &= started.elapsed() < QUIET;
        let summary = format!("saved {round}");
        live.right("editor save", |store| {
            store.file("a.md").unwrap().is_some_and(|file| file.summary == summary)
        });
    }
    let notices = live.pending();
    assert!(notices.is_empty() || !was_quick, "{} notices for a save", notices.len());

    fs::rename(&file, live.root.join("f1/a.md")).unwrap();
    live.right("move inside", |store| store.file("f1/a.md").unwrap().is_some());
    assert_eq!(live.notices()[0].kind, "moved");
    assert!(!live.has("a.md"));
    fs::rename(live.root.join("f1/a.md"), live.root.with_file_name("a.md")).unwrap();
    live.right("move out", |store| store.file("f1/a.md").unwrap().is_none());
    assert_eq!(live.notices()[0].removed, ["f1/a.md"]);

    let count = |store: &Store| store.stats().unwrap().files;
    fs::remove_dir_all(live.root.join("f2")).unwrap();
    live.right("delete 300 files", |store| count(store) == 1_700);
    live.grouped(300, |notice| notice.removed.len());

    live.git(&["init", "-q", "-b", "main"]);
    live.git(&["add", "."]);
    live.git(&["commit", "-qm", "all"]);
    live.git(&["checkout", "-qb", "small"]);
    live.git(&["rm", "-rq", "f3"]);
    live.git(&["commit", "-qm", "less"]);
    live.right("git rm of 300", |store| count(store) == 1_400);
    live.grouped(300, |notice| notice.removed.len());
    live.git(&["checkout", "-q", "main"]);
    live.right("git checkout back", |store| count(store) == 1_700);
    live.grouped(300, |notice| notice.restored.len());

    let away = live.root.with_file_name("away");
    fs::rename(&live.root, &away).unwrap();
    std::thread::sleep(Duration::from_millis(900));
    assert_eq!(count(&live.store), 1_700);
    fs::rename(&away, &live.root).unwrap();
    std::thread::sleep(Duration::from_millis(900));
    assert_eq!(count(&live.store), 1_700);
    write(&live.root.join("late.md"), "late\n");
    live.right("new file after the root came back", |store| store.file("late.md").unwrap().is_some());

    // The documents in this folder belong to the project once Git tracks them, and `git add` is the only sign.
    write(&live.root.join("docs/build/plan.md"), "plan\n");
    std::thread::sleep(Duration::from_millis(500));
    assert!(!live.has("docs/build/plan.md"));
    live.git(&["add", "docs/build/plan.md"]);
    live.right("git add in a build folder", |store| store.file("docs/build/plan.md").unwrap().is_some());

    live.settle();
    live.git(&["status"]);
    write(&live.root.join("node_modules/x/y.js"), "noise");
    assert!(live.reports.recv_timeout(Duration::from_millis(500)).is_err());

    drop(live.watcher.take());
    fs::remove_file(live.root.join("late.md")).unwrap();
    std::thread::sleep(Duration::from_millis(400));
    assert!(live.has("late.md"));
    index::sync(&live.store, Duration::from_secs(20)).unwrap();
    assert_eq!(live.notices()[0].removed, ["late.md"]);
}
