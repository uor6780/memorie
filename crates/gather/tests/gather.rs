use gather::{Request, gather};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::Path};

fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = dir.path().join("p").join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    dir
}

fn ask(root: &Path, request: Value) -> String {
    let request: Request = serde_json::from_value(request).unwrap();
    gather(root, &request).unwrap().text
}

/// Every numbered line of the reply, checked against the file it came from.
fn check(root: &Path, text: &str) -> BTreeSet<(String, usize)> {
    let mut path = String::new();
    let mut seen = BTreeSet::new();
    for line in text.lines() {
        if let Some(header) = line.strip_prefix("== ") {
            path = header.rsplit_once(" (").unwrap().0.to_owned();
            continue;
        }
        let Some((number, body)) = line.split_once('\t') else { continue };
        let Ok(number) = number.parse::<usize>() else { continue };
        let source = fs::read_to_string(root.join(&path)).unwrap();
        assert_eq!(source.lines().nth(number - 1), Some(body), "{path}:{number}");
        assert!(seen.insert((path.clone(), number)), "{path}:{number} came twice");
    }
    seen
}

#[test]
fn lines_are_exact_and_overlaps_come_once() {
    let text: String = (1..=90).map(|n| format!("\tlet  línea_{n} = \"  <memorie> {n}\";  \n")).collect();
    let dir = project(&[("src/a.rs", &text), ("b.txt", "one\n\n  three")]);
    let root = dir.path().join("p");
    let text = ask(&root, json!({
        "read": ["src/a.rs:10-20,15-30", "src/a.rs:28-31", "./b.txt"],
        "search": [{ "pattern": "línea_3[01]\\b", "context": 2 }],
    }));
    let seen = check(&root, &text);
    let lines: Vec<_> = seen.iter().filter(|(path, _)| path == "src/a.rs").map(|(_, line)| *line).collect();
    assert_eq!(lines, (10..=33).collect::<Vec<_>>());
    assert_eq!(seen.len(), 24 + 3);
    assert!(text.contains("2 lines in 1 files; src/a.rs:30-31"), "{text}");
}

#[test]
fn this_repository_comes_back_exactly() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = ask(root, json!({
        "read": ["src/lib.rs"], "outline": ["src/files.rs"], "symbol": ["by_brackets", "Symbol::find"],
        "search": ["pub fn"], "max_tokens": 20000,
    }));
    let seen = check(root, &text);
    assert!(seen.len() > 400 && !text.contains("\nNOT SHOWN"), "{}", seen.len());
    assert!(text.contains("symbol by_brackets: src/code.rs:"));
}

#[test]
fn nothing_outside_the_project_is_read() {
    let dir = project(&[("a.txt", "inside\n"), ("../other/b.txt", "OUTSIDE\n")]);
    let root = dir.path().join("p");
    let absolute = dir.path().join("other/b.txt");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&absolute, root.join("link.txt")).unwrap();
        std::os::unix::fs::symlink(dir.path().join("other"), root.join("linked")).unwrap();
    }
    let text = ask(&root, json!({
        "read": ["../other/b.txt", absolute, "link.txt", "linked/b.txt", "a.txt"],
        "outline": ["link.txt"], "search": ["OUTSIDE"], "glob": ["**"],
    }));
    assert_eq!(text.matches("outside the project, refused").count(), 5, "{text}");
    assert!(text.contains("1\tinside") && !text.contains("1\tOUTSIDE") && text.contains("0 lines in 0 files"));
    assert!(text.contains("glob \"**\": 1 files"), "{text}");
}

#[test]
fn secrets_and_ignored_files_stay_closed() {
    let key = format!("sk-{}", "a1b2c3d4".repeat(5));
    let pem = format!("-----BEGIN PRIVATE KEY-----\n{0}\n{0}\n-----END PRIVATE KEY-----", "QUJD".repeat(16));
    let dir = project(&[
        (".env", "TOKEN=hunter22x"), ("server.pem", "hunter22x"), (".aws/config", "hunter22x"),
        ("google-credentials.json", "hunter22x"), (".gitignore", "private/\n"), ("private/x.txt", "hunter22x"),
        ("app.py", &format!("a = 1\nkey = '{key}'\nb = 2\nP = '''{pem}'''\nlast = 3\n")),
    ]);
    let root = dir.path().join("p");
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join(".env"), root.join("notes.txt")).unwrap();
    let text = ask(&root, json!({
        "read": [".env", "server.pem", ".aws/config", "google-credentials.json", "private/x.txt", "notes.txt", "app.py"],
        "search": ["hunter22x", "sk-a1b2", "QUJD"], "glob": ["**"],
    }));
    assert!(!text.contains("TOKEN=") && !text.contains("\thunter") && !text.contains(&key), "{text}");
    assert!(!text.contains("QUJDQUJD"), "{text}");
    assert!(text.contains("\n3\tb = 2\n") && text.contains("\n8\tlast = 3\n"), "{text}");
    assert_eq!(text.matches("may hold secrets").count(), 5, "{text}");
    assert_eq!(text.matches("0 lines in 0 files").count(), 3, "{text}");
    assert!(text.contains("ignored by") && text.contains("masked as [redacted]"));
}

#[test]
fn what_does_not_fit_can_be_asked_for() {
    let long: String = (1..=2000).map(|n| format!("line number {n} of a long file\n")).collect();
    let dir = project(&[("long.txt", &long), ("other.txt", &long), ("small.txt", "small\n")]);
    let root = dir.path().join("p");
    let mut asked = json!(["long.txt", "small.txt", "other.txt"]);
    let mut seen = BTreeSet::new();
    for round in 0.. {
        assert!(round < 40);
        let text = ask(&root, json!({ "read": asked, "max_tokens": 4000 }));
        assert!(text.len() <= 4000 * 3 + 300, "{}", text.len());
        let new = check(&root, &text);
        assert!(!new.is_empty() && seen.is_disjoint(&new));
        assert!(round > 0 || new.contains(&("small.txt".into(), 1)));
        seen.extend(new);
        let Some((_, rest)) = text.split_once("NOT SHOWN") else { break };
        asked = rest.lines().skip(1).map(|line| {
            serde_json::from_str::<Value>(line.rsplit_once(" ~").unwrap().0).unwrap()
        }).collect();
    }
    assert_eq!(seen.len(), 4001);
}

#[test]
fn limits_are_told() {
    let many = "match me\n".repeat(130);
    let dir = project(&[
        ("many.txt", &many), ("bin.dat", "a\0b"), ("wide.js", &"x".repeat(100_000)), ("empty.txt", ""),
        ("big.txt", &"match me\n".repeat(200_000)), ("crlf.txt", "a\r\nb\r\n"),
    ]);
    let root = dir.path().join("p");
    let text = ask(&root, json!({
        "read": ["bin.dat", "wide.js", "empty.txt", "missing.txt", "crlf.txt:1-2", "many.txt:500-600", "."],
        "search": "match me",
    }));
    for part in [
        "bin.dat: binary, 3 bytes", "\"wide.js:1\" ~33335 (one line, too long", "empty.txt: empty file",
        "missing.txt: not found", "crlf.txt (2 lines, CRLF)", "only 130 lines", "is a folder",
        "130 lines in 1 files", "first 100 shown; for all send \"max\":130", "over 1024 kB not searched: big.txt",
    ] {
        assert!(text.contains(part), "missing {part}\n{text}");
    }
    assert!(gather(&root, &Request::default()).is_err());
    assert!(serde_json::from_value::<Request>(json!({ "files": ["a"] })).is_err());
}

#[test]
fn definitions_come_whole() {
    let dir = project(&[
        ("a.rs", "/// Doc.\n#[inline]\npub fn run<'a>(\n    x: &'a str,\n) -> [u8; 4]\nwhere\n    u8: Copy,\n{\n    let s = \"}\"; // }\n    let c = '{';\n    let r = r#\"\n}\n\"#;\n    todo!()\n}\n\nstruct Unit;\nimpl Unit {\n    fn go(&self) {}\n}\nimpl Other {\n    fn go(&self) {\n        1;\n    }\n}\n"),
        ("b.py", "@cache\ndef load(\n    a,\n):\n    x = 1\n\n    return x\n\nz = 1\n"),
        ("c.ts", "export class Cart {\n  add(item: Item): void {\n    this.x();\n  }\n}\nexport const total = (a) => {\n  return a\n}\ntype Id = string\nconst z = 1\n"),
    ]);
    let root = dir.path().join("p");
    for (name, place) in [
        ("run", "a.rs:1-15"), ("a::Unit", "a.rs:17-17"), ("s", "a.rs:9-9"), ("Other::go", "a.rs:22-24"), ("load", "b.py:1-7"),
        ("Cart.add", "c.ts:2-4"), ("total", "c.ts:6-8"), ("Id", "c.ts:9-9"),
    ] {
        let text = ask(&root, json!({ "symbol": name }));
        assert!(text.contains(&format!("symbol {name}: {place}\n")), "{name}: {text}");
        check(&root, &text);
    }
    let text = ask(&root, json!({ "outline": ["a.rs", "c.ts"] }));
    let seen: Vec<_> = check(&root, &text).into_iter().map(|(_, line)| line).collect();
    assert_eq!(seen, [3, 17, 18, 19, 21, 22, 1, 2, 6, 9, 10]);
}

#[test]
fn many_long_answers_stay_within_the_size_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "word\n\n\n".repeat(400)).unwrap();
    let searches: Vec<_> = (0..90).map(|at| serde_json::json!({ "pattern": format!("word|{at}"), "context": 1 })).collect();
    let request: Request = serde_json::from_value(serde_json::json!({ "search": searches, "max_tokens": 2000 })).unwrap();
    let text = gather(dir.path(), &request).unwrap().text;
    assert!(text.len() < 7_000 && text.contains("INCOMPLETE:"), "{}", text.len());
}

#[test]
fn an_outline_has_the_right_lines_of_each_language() {
    let cases: &[(&str, &str, &[usize])] = &[
        ("a.rs", "use std::fmt;\npub const MAX: usize = 3;\nimpl<'a> Basket<'a> {\n    pub(crate) fn total(&self) -> usize {\n        let n = 0;\n        n\n    }\n}\n", &[2, 3, 4]),
        ("a.ts", "export default class Basket extends Base<Line> {\n  private lines: Line[] = [];\n  get total(): number {\n    return this.lines.reduce((sum, line) => sum + line, 0);\n  }\n  onClick = (event: Event) => {\n    const send = (now) => {\n    };\n  };\n}\nexport const useBasket = () => {\n  if (open) {\n  }\n};\n", &[1, 3, 6, 11]),
        ("a.py", "import os\nLIMIT = 3\nRATES: dict[str, int] = {\n    'es': 4,\n}\nlimit = LIMIT\nclass Basket:\n    @property\n    def total(self):\n        n = 0\n    async def add(\n        self,\n    ):\n        pass\nif MAX == 3:\n    main()\n", &[2, 3, 7, 9, 11]),
        ("a.go", "package shop\n\nconst Max = 3\n\ntype Payer interface {\n\tPay(int) error\n}\n\nfunc (b *Basket) Total() int {\n\tn := 0\n\treturn n\n}\n", &[3, 5, 9]),
        ("a.swift", "@main\nstruct Shop: App {\n    @State private var count = 0\n    var body: some Scene {\n        Group { Text(\"init\") }\n    }\n    init(lines: [Line]) {\n        let n = 1\n    }\n    @MainActor func load() async {\n    }\n    mutating func clear() { }\n}\n", &[2, 4, 7, 10, 12]),
        ("a.html", "<html>\n<head>\n<style>\n.a { color: red }\n</style>\n</head>\n<body>\n<p>Cheap</p>\n<button class=\"b\" id=\"buy\">Buy</button>\n<script>\nfunction pay(card) {\n  return card;\n}\n</script>\n</body>\n</html>\n", &[2, 3, 7, 9, 10, 11]),
        ("a.css", "/* Colours */\n:root {\n  --ink: #111;\n}\n.card,\n.panel > a:hover {\n  color: red;\n}\n@media (max-width: 600px) {\n  .card { color: blue; }\n}\na { color: green }\n", &[1, 2, 6, 9]),
    ];
    for (path, text, wanted) in cases {
        let dir = project(&[(path, text)]);
        let root = dir.path().join("p");
        let seen: Vec<usize> = check(&root, &ask(&root, json!({ "outline": [path] }))).into_iter().map(|(_, line)| line).collect();
        assert_eq!(&seen, wanted, "{path}");
    }
}

#[test]
fn an_outline_cuts_long_lines_and_a_read_does_not() {
    let long = format!("function pay(card) {{ return '{}'; }}\n", "é".repeat(400));
    let dir = project(&[("a.js", &long)]);
    let root = dir.path().join("p");
    let text = ask(&root, json!({ "outline": ["a.js"] }));
    assert!(text.contains("1\tfunction pay(card) {") && text.contains(" more]") && text.len() < 300, "{text}");
    let text = ask(&root, json!({ "outline": ["a.js"], "read": ["a.js"] }));
    assert!(text.contains(long.trim_end()), "{text}");
}
