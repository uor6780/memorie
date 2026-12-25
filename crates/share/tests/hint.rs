use std::{env, fs, process::Command};

/// The only test here, because it changes the environment of the whole process.
#[test]
fn the_hint_shows_until_this_computer_joins_or_says_no() {
    let dir = tempfile::tempdir().unwrap();
    // SAFETY: no other thread of this program reads the environment yet.
    unsafe {
        env::set_var("MEMORIE_HOME", dir.path().join("memorie"));
        env::set_var("HOME", dir.path());
    }
    let root = dir.path().join("shop");
    fs::create_dir_all(&root).unwrap();
    assert!(Command::new("git").args(["init", "-q"]).current_dir(&root).status().unwrap().success());
    assert_eq!(share::hint(&root), None);
    fs::write(root.join("MEMORIE.md"), "# Somebody else's page\n").unwrap();
    assert_eq!(share::hint(&root), None);
    assert!(share::run(&root, share::Action::Share).is_err(), "it would have replaced that page");
    fs::remove_file(root.join("MEMORIE.md")).unwrap();

    share::run(&root, share::Action::Share).unwrap();
    assert_eq!(share::hint(&root), None);
    let page = fs::read(root.join("MEMORIE.md")).unwrap();
    let other = dir.path().join("other");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("MEMORIE.md"), &page).unwrap();
    let line = share::hint(&other).unwrap();
    assert!(line.contains("memorie share --get") && !line.contains('\n'));

    share::run(&root, share::Action::Off).unwrap();
    fs::write(root.join("MEMORIE.md"), &page).unwrap();
    assert_eq!(share::hint(&root), None);
}
