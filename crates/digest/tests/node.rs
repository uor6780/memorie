//! Real output of Node 22's own test runner, in its two formats.

use digest::record_run;
use std::fs;
use store::{ErrorRow, Store};

const TAP: &str = include_str!("node/failed.tap");
const SPEC: &str = include_str!("node/failed.spec");

struct Project {
    store: Store,
    _dir: tempfile::TempDir,
}

fn project() -> Project {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap().join("app");
    fs::create_dir_all(root.join("src")).unwrap();
    for name in ["a", "b"] {
        fs::write(root.join(format!("src/{name}.test.js")), "x\n").unwrap();
    }
    Project { store: Store::open_at(&dir.path().join("data/memory.db"), &root).unwrap(), _dir: dir }
}

impl Project {
    fn fail(&self, output: &str) -> Vec<ErrorRow> {
        let output = output.replace("/work/app", self.store.root.to_str().unwrap());
        record_run(&self.store, "s", "claude", "npm test", &output, Some(false)).unwrap().new_errors
    }
}

#[test]
fn each_failed_test_is_an_error_with_its_place() {
    for output in [TAP, SPEC] {
        let errors = project().fail(output);
        let found: Vec<_> = errors.iter().map(|error| (error.path.as_deref().unwrap(), error.line.unwrap())).collect();
        assert_eq!(found, [5, 9, 10, 11].map(|line| ("src/a.test.js", line)), "{errors:#?}");
        for (error, parts) in errors.iter().zip([
            ["adds: ", "strictly equal: 1 !== 2"],
            ["is empty: ", "a: 1"],
            ["throws: ", "Cannot read properties of null (reading 'x')"],
            ["says why: ", "total is wrong"],
        ]) {
            assert!(parts.iter().all(|part| error.message.contains(part)), "{}", error.message);
        }
    }
}

#[test]
fn the_same_error_is_known_in_the_other_format() {
    let project = project();
    assert_eq!(project.fail(TAP).len(), 4);
    assert!(project.fail(SPEC).is_empty());
}

#[test]
fn a_file_that_cannot_be_read_says_why() {
    for output in [include_str!("node/broken.tap"), include_str!("node/broken.spec")] {
        let errors = project().fail(output);
        assert_eq!(errors.len(), 1, "{errors:#?}");
        assert_eq!(errors[0].path.as_deref(), Some("src/b.test.js"));
        assert!(errors[0].message.contains("SyntaxError: Unexpected token"), "{}", errors[0].message);
    }
}

#[test]
fn a_pass_closes_them() {
    for output in [include_str!("node/passed.tap"), include_str!("node/passed.spec")] {
        // With the exit status, and for an agent that does not give it.
        for (text, ok) in [("", Some(true)), (output, None)] {
            let project = project();
            project.fail(TAP);
            let report = record_run(&project.store, "s", "claude", "npm test", text, ok).unwrap();
            assert_eq!(report.closed.len(), 4);
        }
    }
    let project = project();
    project.fail(TAP);
    assert!(record_run(&project.store, "s", "claude", "npm test", TAP, None).unwrap().closed.is_empty());
}
