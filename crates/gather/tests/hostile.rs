//! Cases where a reply could look complete or right without being so.

use gather::{Request, gather};
use serde_json::{Value, json};
use std::{fs, path::Path, time::Instant};

fn project(files: &[(&str, &[u8])]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    dir
}

fn ask(root: &Path, request: Value) -> String {
    let request: Request = serde_json::from_value(request).unwrap();
    gather(root, &request).unwrap().text
}

#[test]
fn folders_with_brackets_are_found() {
    let dir = project(&[("app/[id]/page.tsx", b"needle\n"), ("app/i/page.tsx", b"needle\n")]);
    let text = ask(dir.path(), json!({ "search": [{ "pattern": "needle", "path": "app/[id]" }] }));
    assert!(text.contains("== app/[id]/page.tsx") && !text.contains("== app/i/"), "{text}");
    let text = ask(dir.path(), json!({ "read": "app/[id]" }));
    let hint = text.split("use glob \"").nth(1).unwrap().split('"').next().unwrap();
    let text = ask(dir.path(), json!({ "glob": hint }));
    assert!(text.contains("app/[id]/ page.tsx"), "{hint}\n{text}");
}

#[test]
fn unlisted_folders_can_be_listed() {
    let names: Vec<String> = (0..400)
        .map(|n| format!("app/[slug]/a_rather_long_name_of_a_file_{n}.ts"))
        .chain((0..400).map(|n| format!("a_rather_long_name_of_a_file_{n}.md")))
        .collect();
    let files: Vec<(&str, &[u8])> = names.iter().map(|name| (name.as_str(), &b"x\n"[..])).collect();
    let dir = project(&files);
    let text = ask(dir.path(), json!({ "glob": "**", "max_tokens": 500 }));
    let hints: Vec<_> = text.split("send as glob: ").nth(1).unwrap().split('"').skip(1).step_by(2).collect();
    assert_eq!(hints.len(), 2, "{text}");
    for hint in hints {
        let text = ask(dir.path(), json!({ "glob": hint, "max_tokens": 20000 }));
        assert!(text.contains(": 400 files"), "{hint}: {}", &text[..300]);
    }
}

#[test]
fn a_search_that_could_not_look_says_so() {
    let dir = project(&[("src/a.rs", b"needle\nnext\n"), ("src/latin.txt", b"needle caf\xe9\n")]);
    let text = ask(dir.path(), json!({ "search": [{ "pattern": "needle", "path": "scr" }] }));
    assert!(text.contains("no file at this path"), "{text}");
    let absolute = dir.path().join("src");
    let text = ask(dir.path(), json!({ "search": [{ "pattern": "needle", "path": absolute }] }));
    assert!(text.contains("1\tneedle"), "{text}");
    assert!(text.contains("not UTF-8, not searched: src/latin.txt"), "{text}");
    let text = ask(dir.path(), json!({ "search": ["needle\\nnext"] }));
    assert!(text.contains("one line at a time"), "{text}");
}

#[test]
fn python_definitions_are_not_cut_by_text_at_the_margin() {
    let source = "def load():\n    q = \"\"\"\nSELECT 1\n\"\"\"\n# note\n    return q\n\ndef after():\n    pass\n";
    let dir = project(&[("a.py", source.as_bytes())]);
    let text = ask(dir.path(), json!({ "symbol": "load" }));
    assert!(text.contains("symbol load: a.py:1-6\n"), "{text}");
}

#[test]
fn definitions_that_go_on_after_a_brace_are_whole() {
    let source = "type A = {\n  x: 1\n} & {\n  y: 2\n} &\n  Other\nexport const list = {\n  a: 1\n}\n  .map(go)\nconst z = 1\n";
    let dir = project(&[("a.ts", source.as_bytes())]);
    let text = ask(dir.path(), json!({ "symbol": "A" }));
    assert!(text.contains("a.ts:1-6\n"), "{text}");
    let text = ask(dir.path(), json!({ "symbol": "list" }));
    assert!(text.contains("a.ts:7-10\n"), "{text}");
    let source = "type B = X<\n  [\n    y,\n  ]\n>;\ntype C<S> = S extends {a: 1}\n  ? D\n  : E\nexport const F =\n/*@__PURE__*/\ncore(() => {\n  return 1;\n});\n";
    let dir = project(&[("b.ts", source.as_bytes())]);
    for (name, place) in [("B", "1-5"), ("C", "6-8"), ("F", "9-13")] {
        let text = ask(dir.path(), json!({ "symbol": name }));
        assert!(text.contains(&format!("b.ts:{place}\n")), "{text}");
    }
}

#[test]
fn many_scattered_lines_do_not_overflow_the_reply() {
    let long: String = (0..60_000).map(|n| if n % 2 == 0 { "needle\n" } else { "x\n" }).collect();
    let dir = project(&[("a.txt", long.as_bytes())]);
    for context in [0, 1] {
        let asked = json!({ "search": [{ "pattern": "needle", "max": 100000, "context": context }], "max_tokens": 1000 });
        let text = ask(dir.path(), asked);
        assert!(text.len() < 5_000, "{}", text.len());
        let hint = text.split("read items:\n").nth(1).unwrap();
        let next: Value = serde_json::from_str(hint.lines().next().unwrap().rsplit_once(" ~").unwrap().0).unwrap();
        assert!(ask(dir.path(), json!({ "read": next })).contains("\tneedle"));
    }
}

#[test]
fn secrets_with_other_names_stay_closed() {
    let names = [
        ".env.local", "prod.env", ".envrc", "id_ed25519", "deploy.key", ".docker/config.json", "kubeconfig",
        "terraform.tfstate", ".netrc", "service-account.json", "secrets.yaml", "my-secret.json", "auth.json",
        ".config/gh/hosts.yml", ".ENV", "client_secret_1.json", ".env~", ".cargo/credentials.toml",
    ];
    let files: Vec<(&str, &[u8])> = names.iter().map(|name| (*name, &b"zebra41\n"[..])).collect();
    for file in files {
        let dir = project(&[file]);
        let text = ask(dir.path(), json!({ "read": file.0, "search": ["zebra41"] }));
        assert!(!text.contains("\tzebra41"), "{}: {text}", file.0);
    }
}

#[test]
fn odd_text_and_ranges() {
    let dir = project(&[
        ("mixed.txt", b"a\r\nb\nc \r\n"), ("bom.rs", "\u{feff}fn x() {}\n".as_bytes()), ("sep.txt", "a\u{2028}b\x0cc\rd\ne".as_bytes()),
    ]);
    let text = ask(dir.path(), json!({ "read": ["mixed.txt", "bom.rs", "sep.txt:2-999999999", "sep.txt:0-1"] }));
    assert!(text.contains("mixed.txt (3 lines, some CRLF)"), "{text}");
    assert!(text.contains("1\ta\n2\tb\n3\tc \n"), "{text}");
    assert!(text.contains("1\ta\u{2028}b\x0cc\rd\n"), "{text}");
    let text = ask(dir.path(), json!({ "symbol": "x" }));
    assert!(text.contains("fn x()"), "{text}");
}

#[test]
fn a_hard_pattern_ends_in_time() {
    let dir = project(&[("a.txt", "ab".repeat(500_000).as_bytes()), ("b.txt", "ab ab ab\n".repeat(100_000).as_bytes())]);
    for pattern in ["(a|b|ab)*c$", "(?:[ab ]{0,300}x){2}", "(a+)+$", "(?:\\w{1,400}\\s*){3}z"] {
        let started = Instant::now();
        ask(dir.path(), json!({ "search": [pattern] }));
        eprintln!("{pattern}: {:?}", started.elapsed());
        assert!(started.elapsed().as_secs() < 20, "{pattern}: {:?}", started.elapsed());
    }
}

#[test]
fn a_method_of_a_child_class_is_not_the_one_asked_for() {
    let python = "class Base:\n    \"\"\"Doc\n\ntext at the margin\n\"\"\"\n    def go(self):\n        return '\"\"\"'\n\nclass Child(Base):\n    def go(self):\n        return 2\n";
    let rust = "struct Cart<T>(T);\nimpl<T> Cart<T>\nwhere\n    T: Copy,\n{\n    fn add(&self) {}\n}\nimpl Other {\n    fn add(&self) {}\n}\n";
    let go = "func (c *Cart) Total() int {\n\treturn 1\n}\nfunc (o *Order) Total() int {\n\treturn 2\n}\n";
    let dir = project(&[("a.py", python.as_bytes()), ("b.rs", rust.as_bytes()), ("c.go", go.as_bytes())]);
    for (name, place) in [("Base.go", "a.py:6-7"), ("Child.go", "a.py:10-11"), ("Cart::add", "b.rs:6-6"), ("Order.Total", "c.go:4-6")] {
        let text = ask(dir.path(), json!({ "symbol": name }));
        assert!(text.contains(&format!("symbol {name}: {place}\n")), "{text}");
    }
}

/// They could write lines of their own in the reply.
#[cfg(unix)]
#[test]
fn names_of_more_than_one_line_are_not_read() {
    let dir = project(&[("a.py", b"x = 1\n"), ("b\nFORGED.py", b"x = 1\n"), ("b\u{2028}FORGED.py", b"x = 1\n"), ("c\rFORGED/d.py", b"x = 1\n")]);
    let text = ask(dir.path(), json!({"glob": ["**/*.py"], "search": ["x = 1"]}));
    assert!(text.contains("a.py") && !text.contains("FORGED"), "{text}");
}
