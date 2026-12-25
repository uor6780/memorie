//! Outputs whose short form could mislead.

use digest::{Earlier, shorten_output};
use std::time::Duration;

fn short(cmd: &str, out: &str) -> String {
    shorten_output(cmd, out, 3_000, 7, &[], false).unwrap_or_else(|| out.to_owned())
}

#[test]
fn a_path_with_numbers_is_not_split() {
    let names: String = (0..30).map(|n| format!("var/logs/2024-01-{:02}-server\n", n % 28 + 1)).collect();
    let text = short("find var -type f", &names);
    assert!(!text.contains("lines in"), "{text}");
    let hits: String = (0..30).map(|n| format!("var/logs/2024-01-15-server:{n}:  request {n}\n")).collect();
    let text = short("grep -rn request var", &hits);
    assert!(text.contains("[30 lines in var/logs/2024-01-15-server]\n0:  request 0\n"), "{text}");
}

#[test]
fn a_failure_inside_progress_is_kept() {
    let routine: String = (0..200).map(|n| format!("   Compiling crate{n} v1.0.0\n")).collect();
    for problem in [
        "Installing foo failed: disk is full",
        "Downloading model: permission denied",
        "Segmentation fault (core dumped)",
        "connect ECONNREFUSED 127.0.0.1:5432",
        "Unable to reach the registry",
        "Out of memory",
        "Updating index: could not resolve host",
    ] {
        let more: String = (0..200).map(|n| format!("some program text {n}\n")).collect();
        let out = format!("{routine}{more}{problem}\n{more}{routine}");
        let text = short("cargo build", &out);
        assert!(text.contains(problem), "{problem}\n{text}");
        assert!(text.len() < out.len());
    }
}

#[test]
fn other_text_removed_is_not_called_routine() {
    let out: String = (0..400).map(|n| format!("some program text {n}\n")).collect();
    let text = short("cargo test", &out);
    assert!(text.contains("lines omitted") && !text.contains("routine lines)"), "{text}");
}

#[test]
fn an_error_overwritten_by_a_progress_bar_is_kept() {
    let mut out = String::from("start\n");
    for n in 0..100 {
        out += &format!("\r{n}% [#####     ] 0 errors");
        if n == 40 {
            out += "\rerror: part 7 is corrupt";
        }
    }
    out += "\r100% done\n";
    let text = short("./download", &out);
    assert!(text.contains("error: part 7 is corrupt") && text.contains("100% done"), "{text}");
    assert!(text.len() < 400, "{text}");
}

#[test]
fn text_of_files_shown_by_other_tools_is_exact() {
    let place = "packages/server/src/routes/users.ts:3: text\n".repeat(60);
    for cmd in ["perl -ne 'print if 1..80' a.txt", "tac a.txt", "more a.txt", "cut -c1-200 a.txt", "/bin/cat a.txt", "git stash show -p"] {
        assert_eq!(shorten_output(cmd, &place, 3_000, 7, &[], false), None, "{cmd}");
    }
}

/// Under 5 seconds of the processor, so that other programs on a busy computer do not count.
fn is_quick(work: impl Fn()) -> bool {
    let started = used();
    work();
    used() - started < Duration::from_secs(5)
}

/// The processor time of this thread.
#[cfg(unix)]
fn used() -> Duration {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: the clock exists on every Unix we build for, and `time` is ours to write.
    assert_eq!(unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) }, 0);
    Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
}

#[cfg(not(unix))]
fn used() -> Duration {
    static START: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);
    START.elapsed()
}

#[test]
fn long_outputs_with_many_problems_are_quick() {
    let out: String = (0..40_000).map(|n| format!("src/a{n}.rs:4: error: broken\n")).collect();
    let before = format!("first line\n{out}");
    let after = format!("{out}last line\n");
    let earlier = [Earlier { id: 3, command: "./report", shown: &before }];
    assert!(is_quick(|| drop(shorten_output("./report", &after, 3_000, 9, &earlier, false))));
}

#[test]
fn the_way_back_gives_the_original() {
    let out: String = (0..60).map(|n| format!("packages/server/src/routes/users.ts:{n}: text\n")).collect();
    for cmd in ["memorie show 7", "~/.local/bin/memorie show event:7", "memorie show 7 | head -80"] {
        assert_eq!(shorten_output(cmd, &out, 3_000, 9, &[], false), None, "{cmd}");
    }
}

#[test]
fn a_run_without_tests_or_with_coverage_says_so() {
    let mut out: String = (0..80).map(|n| format!("ok  \texample.com/p{n}\t0.2s\n")).collect();
    out += "ok  \texample.com/a\t0.2s [no tests to run]\nok  \texample.com/b\t0.3s\tcoverage: 12.5% of statements\n";
    let text = short("go test ./... -run Total -cover", &out);
    assert!(text.contains("[no tests to run]") && text.contains("12.5%") && !text.contains("p7\t"), "{text}");
}

#[test]
fn huge_outputs_are_quick() {
    let mixed: String = (0..60_000).map(|n| format!("src/a-{}-b/f{}.rs:{n}: same text here\n", n % 7, n % 50)).collect();
    let wide = format!("a/b.js:1:{}", "needle x-1-".repeat(200_000));
    let same = "the very same line\n".repeat(60_000);
    let bars = "\r[####   ] failed to reach host 12".repeat(60_000);
    for out in [&mixed, &wide, &same, &bars] {
        let before = format!("start\n{out}");
        for cmd in ["grep -rn needle a", "./run", "cargo test"] {
            let earlier = [Earlier { id: 1, command: cmd, shown: &before[..before.len() / 2] }];
            assert!(is_quick(|| drop(shorten_output(cmd, out, 3_000, 9, &earlier, false))), "{cmd} {}", &out[..20]);
        }
    }
}
