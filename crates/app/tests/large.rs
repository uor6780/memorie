//! How long a very large project takes to reach the page. Run it with a memory of its own:
//! `MEMORIE_HOME=$(mktemp -d) cargo test --release -p app --test large -- --ignored --nocapture`

use std::{
    fs,
    time::{Duration, Instant},
};
use store::{Store, registry};

const FOLDERS: usize = 1000;
const FILES_IN_EACH: usize = 50;

#[test]
#[ignore = "writes 50,000 files and needs MEMORIE_HOME"]
fn a_large_project_reaches_the_page_quickly() {
    assert!(std::env::var_os("MEMORIE_HOME").is_some(), "set MEMORIE_HOME to a new folder");
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    for folder in 0..FOLDERS {
        let inside = root.join(format!("part{}/area{}/unit{folder}", folder % 10, folder % 100));
        fs::create_dir_all(&inside).unwrap();
        for file in 0..FILES_IN_EACH {
            fs::write(inside.join(format!("f{file}.ts")), format!("export const value{file} = {folder};\n")).unwrap();
        }
    }
    let timed = |what: &str, run: &mut dyn FnMut()| {
        let start = Instant::now();
        run();
        println!("{what}: {} ms", start.elapsed().as_millis());
        start.elapsed()
    };
    let store = Store::open(&root).unwrap();
    timed("first scan", &mut || {
        while !index::sync(&store, Duration::from_secs(120)).unwrap().complete {}
    });
    let project = registry::touch(&root).unwrap();
    timed("sizes", &mut || drop(index::sizes(&root)));
    timed("sizes again", &mut || drop(index::sizes(&root)));
    let projects = [project];
    let mut length = 0;
    timed("export", &mut || length = app::export(&projects).len());
    let again = timed("export again", &mut || length = app::export(&projects).len());
    println!("{} files, {length} characters", store.stats().unwrap().files);
    assert!(again < Duration::from_millis(500), "an update of a large project holds back the others");
}
