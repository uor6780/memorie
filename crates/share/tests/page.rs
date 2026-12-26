use std::{env, fs, path::Path, process::Command};

const ABOUT: &str = "A shop for tea. It is for people without time.";

fn page(root: &Path) -> String {
    fs::read_to_string(root.join("MEMORIE.md")).unwrap()
}

/// The only test here, because it changes the environment of the whole process.
#[test]
fn the_page_keeps_what_others_wrote() {
    let dir = tempfile::tempdir().unwrap();
    // SAFETY: no other thread of this program reads the environment yet.
    unsafe {
        env::set_var("MEMORIE_HOME", dir.path().join("memorie"));
        env::set_var("HOME", dir.path());
    }
    let folder = |name: &str| {
        let root = dir.path().join(name);
        fs::create_dir_all(&root).unwrap();
        assert!(Command::new("git").args(["init", "-q"]).current_dir(&root).status().unwrap().success());
        fs::canonicalize(root).unwrap()
    };

    // Sharing uses the page that is there, and its end leaves it as it was.
    let root = folder("shop");
    assert_eq!(share::create_page(&root).unwrap(), ["MEMORIE.md"]);
    assert!(share::create_page(&root).unwrap().is_empty(), "nothing changed");
    let start = page(&root).find("Not written yet").unwrap();
    let end = page(&root).find("\n\n<!-- memorie:kept").unwrap();
    let mut text = page(&root);
    text.replace_range(start..end, ABOUT);
    fs::write(root.join("MEMORIE.md"), text + "\n## Mine\n\nAlso mine.\n").unwrap();
    share::run(&root, share::Action::Share).unwrap();
    let shared = page(&root);
    assert!(shared.contains(ABOUT) && shared.contains("Also mine.") && shared.contains("<!-- memorie:shared-map v1 -->"), "{shared}");
    share::run(&root, share::Action::Off).unwrap();
    let left = page(&root);
    assert!(left.contains(ABOUT) && left.contains("Also mine.") && left.contains("## Carrying on"), "{left}");
    assert!(!left.contains("shared-map") && !root.join("AGENTS.md").exists(), "{left}");

    // What stands in for "About" is no purpose, also when an editor broke the line.
    let root = folder("unsaid");
    share::create_page(&root).unwrap();
    fs::write(root.join("MEMORIE.md"), page(&root).replace("sentences on", "sentences\non")).unwrap();
    share::create_page(&root).unwrap();
    let store = store::Store::open(&root).unwrap();
    index::sync(&store, std::time::Duration::from_secs(60)).unwrap();
    assert!(store.purpose("project").unwrap().is_none() && store.purposes().unwrap().iter().all(|one| one.subject != "project"));

    // A page of 0.1.6 becomes one of these in its place, with what somebody added to it.
    let root = folder("earlier");
    let earlier = "<!-- memorie:shared-map v1 -->\n# Shared project map\n\nThis project keeps a map of itself with [Memorie](https://getmemorie.pages.dev), a memory.\n\nOur own words.\n";
    fs::write(root.join("MEMORIE.md"), earlier).unwrap();
    share::create_page(&root).unwrap();
    let new = page(&root);
    assert!(new.starts_with("<!-- memorie:page v1 -->\n# earlier\n\n## About\n") && new.contains("Our own words."), "{new}");
    assert!(new.contains("## Shared map") && !new.contains("# Shared project map"), "{new}");

    // A page that sharing made goes away with it.
    let root = folder("only-shared");
    share::run(&root, share::Action::Share).unwrap();
    assert!(page(&root).contains("## Shared map"));
    share::run(&root, share::Action::Off).unwrap();
    assert!(!root.join("MEMORIE.md").exists());

    // Somebody else's file of that name is never touched.
    let root = folder("foreign");
    fs::write(root.join("MEMORIE.md"), "# Theirs\n").unwrap();
    assert!(share::create_page(&root).is_err());
    assert_eq!(share::page::offer(&root), None);
    assert_eq!(page(&root), "# Theirs\n");

    // It is offered once, and never after a no or with the pages off.
    let root = folder("asked");
    share::set_pages(false).unwrap();
    assert!(share::page::offer(&root).is_none() && share::create_page(&root).is_err());
    share::set_pages(true).unwrap();
    assert!((0..3).all(|_| share::page::offer(&root).is_some()) && share::page::offer(&root).is_none(), "three times at most");
    let root = folder("answered");
    assert!(!share::page::is_unheard(&root) && share::page::offer(&root).is_some() && share::page::is_unheard(&root));
    share::page::is_asked(&root).unwrap();
    assert!(share::page::offer(&root).is_none() && !share::page::is_unheard(&root));
    // A page written by hand is a yes, also after a no.
    let root = folder("by-hand");
    share::decline_page(&root).unwrap();
    fs::write(root.join("MEMORIE.md"), format!("<!-- memorie:page v1 -->\n# Shop\n\n## About\n\n{ABOUT}\n")).unwrap();
    share::page::adopt(&root).unwrap();
    assert!(share::page::refresh(&store::Store::open(&root).unwrap()).unwrap());
    assert!(page(&root).contains(ABOUT) && page(&root).contains("## Carrying on"));
    let root = folder("declined");
    share::decline_page(&root).unwrap();
    assert_eq!(share::page::offer(&root), None);
    share::create_page(&root).unwrap();
    assert!(page(&root).contains("Not written yet"), "a later yes counts");
}
