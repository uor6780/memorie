use digest::{Earlier, shorten_output, shorten_web};

fn short(cmd: &str, out: &str) -> Option<String> {
    let text = shorten_output(cmd, out, 3_000, 7, &[], false)?;
    assert!(text.len() < out.len());
    assert!(text.ends_with("[shortened by Memorie; full output: memorie show 7]"));
    Some(text)
}

fn code(from: usize, to: usize) -> String {
    (from..to).map(|n| format!("    let value_{n} = compute({n}, \"some text\");\n")).collect()
}

#[test]
fn search_results_name_each_file_once() {
    let mut out = String::new();
    for file in ["packages/server/src/routes/users.ts", "packages/server/src/routes/orders.ts"] {
        for line in 1..12 {
            out += &format!("{file}:{line}:  const row{line} = 1;\n{file}-{}-  next\n", line + 1);
        }
    }
    let text = short("grep -rn -A1 const packages", &out).unwrap();
    assert_eq!(text.matches("routes/users.ts").count(), 1, "{text}");
    assert!(text.contains("[22 lines in packages/server/src/routes/orders.ts]\n1:  const row1 = 1;\n2-  next\n"));
}

#[test]
fn listings_say_the_owner_and_the_folder_once() {
    let listing: String = (0..20)
        .map(|n| format!("-rw-r--r--@   1 someone  staff   {} Jan  3 10:00 file{n}.txt\n", 1000 + n))
        .collect();
    let text = short("ls -la", &listing).unwrap();
    assert!(text.starts_with("[all owned by someone staff]\n-rw-r--r--@ 1000 Jan  3 10:00 file0.txt\n"), "{text}");
    let mixed = listing.replacen("someone", "root", 1);
    assert!(short("ls -la", &mixed).is_none_or(|text| text.contains("root")));

    let paths: String = (0..20).map(|n| format!("./crates/server/src/part{n}.rs\n")).collect();
    let text = short("find . -name '*.rs'", &paths).unwrap();
    assert!(text.starts_with("[20 paths under ./crates/server/src/]\npart0.rs\n"), "{text}");
}

#[test]
fn file_contents_stay_exact() {
    let place = "packages/server/src/routes/users.ts:3: text\n".repeat(60);
    for cmd in [
        "cat notes.txt",
        "sed -n '1,80p' notes.txt",
        "cd app && head -90 notes.txt",
        "git diff",
        "git log -p -3",
        "git show HEAD:notes.txt",
        "ls; cat notes.txt",
        "for f in a b; do cat $f; done",
        "grep -n x a.rs; sed -n 1,9p a.rs",
        "bash <<'E'\ncat notes.txt\nE",
    ] {
        assert_eq!(short(cmd, &place), None, "{cmd}");
    }
}

#[test]
fn long_search_results_keep_what_was_searched() {
    let line = format!("dist/app.js:1:{}needleWord{}", "a b;".repeat(900), "c d;".repeat(900));
    let text = short("grep -rn needleWord dist", &line).unwrap();
    assert!(text.contains("needleWord") && text.contains(" chars...]") && text.len() < 1_200, "{text}");
    let failing = line.replace("c d;c d;", "error: bad;");
    assert_eq!(short("grep -rn needleWord dist", &failing), None);
}

#[test]
fn an_output_already_in_context_is_not_repeated() {
    let shown = code(0, 60);
    let earlier = [Earlier { id: 3, command: "cat src/a.rs", shown: &shown }];
    let text = shorten_output("cat src/a.rs", &shown, 3_000, 9, &earlier, false).unwrap();
    assert!(text.contains("unchanged since the output of `cat src/a.rs` above (id 3)"), "{text}");
    let part = shorten_output("sed -n 11,40p src/a.rs", &code(10, 40), 3_000, 9, &earlier, false).unwrap();
    assert!(part.contains("30 lines, all of it is inside"), "{part}");
    // Gone from the context, or changed: shown whole.
    assert_eq!(shorten_output("cat src/a.rs", &shown, 3_000, 9, &earlier, true), None);
    let edited = shown.replace("compute(30,", "compute(31,");
    assert_eq!(shorten_output("cat src/a.rs", &edited, 3_000, 9, &earlier, false), None);
}

#[test]
fn a_similar_output_shows_only_what_changed_and_every_problem() {
    let before = code(0, 60) + "src/a.rs:4: error: broken\n" + &code(60, 90);
    let after = before.replace("compute(20,", "compute(21,");
    let earlier = [Earlier { id: 3, command: "./report", shown: &before }];
    let text = shorten_output("./report", &after, 3_000, 9, &earlier, false).unwrap();
    assert!(text.contains("compute(21, \"some text\");"), "{text}");
    assert!(text.contains("src/a.rs:4: error: broken"), "{text}");
    assert!(text.len() < 700, "{text}");
    let same = shorten_output("./report", &before, 3_000, 9, &earlier, false).unwrap();
    assert!(same.contains("src/a.rs:4: error: broken"), "{same}");
}

#[test]
fn a_page_fetched_twice_is_shown_once() {
    let page = "A paragraph about the subject of the page, long enough.\nAnother one.\n".repeat(20);
    let earlier = [Earlier { id: 3, command: "https://example.com", shown: &page }];
    assert!(shorten_web(&page, 9, &earlier, false).unwrap().contains("id 3"));
    assert!(shorten_web(&page, 9, &earlier, true).is_none());
}

#[test]
fn small_or_odd_outputs_do_not_break() {
    for out in ["", "\n", "ñ", "a\r\n\x1b[0m", "/:1:", "a/b\na/b\na/b\na/b"] {
        for cmd in ["", "ls", "grep é x", "cargo test", "cat"] {
            assert_eq!(short(cmd, out), None);
        }
    }
    let wide = format!("a/b.js:1:{}", "ñ".repeat(3_000));
    assert!(short("grep -rn é a", &wide).is_some());
}
