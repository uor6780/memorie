use std::{env, fs};
use store::registry;

#[test]
fn forgotten_projects_stay_out_until_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    // No other test here depends on where the data is.
    unsafe { env::set_var("MEMORIE_HOME", dir.path().join("data")) };
    let root = dir.path().join("shop");
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::create_dir_all(root.join("src/deep")).unwrap();
    let root = fs::canonicalize(root).unwrap();
    assert_eq!(registry::project_above(&root.join("src/deep")), Some(root.clone()));
    assert_eq!(registry::project_above(dir.path()), None);

    assert!(registry::add(&root).unwrap() && registry::add(&root).unwrap());
    let known = registry::list().unwrap();
    assert_eq!(known.len(), 1);
    registry::remove(&known[0].id).unwrap();
    assert!(registry::is_ignored(&root).unwrap());
    assert!(!registry::add(&root).unwrap());
    assert!(registry::list().unwrap().is_empty());

    registry::touch(&root).unwrap();
    assert!(!registry::is_ignored(&root).unwrap());
    assert!(registry::add(&root).unwrap());
    assert_eq!(registry::list().unwrap().len(), 1);
}

#[test]
#[cfg(unix)]
fn wide_and_system_folders_are_off_limits() {
    let home = env::home_dir().unwrap();
    for folder in ["/".into(), "/usr".into(), "/System/x".into(), home.clone(), home.parent().unwrap().to_owned()] {
        assert!(store::is_off_limits(&folder), "{}", folder.display());
    }
    assert!(!store::is_off_limits(&home.join("a-project")));
}
