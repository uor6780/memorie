//! Asks the command line next to the app to bring the newest version: each time the app opens, before its window, and
//! then now and again while it is open.

use anyhow::{Context, Result};
use std::{
    env,
    io::{BufRead, BufReader},
    path::Path,
    process::{self, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const EVERY: Duration = Duration::from_secs(4 * 60 * 60);

/// How long the window waits to know whether there is a newer version, and for that version to be in its place.
const ASK: Duration = Duration::from_secs(2);
const BRING: Duration = Duration::from_secs(15);
/// What the app is opened with after an update.
pub const UPDATED: &str = "--updated";
/// What it is opened with in Applications, when it came from another place.
pub const SETTLED: &str = "--settled";

/// Before the window: gives the app its place and its newest version. True when another one opens instead.
pub fn first(may_move: bool) -> bool {
    let Ok(exe) = env::current_exe() else { return false };
    let settled = if may_move { update::settle(agent::check_place(&exe).is_err()) } else { Ok(None) };
    match settled {
        // An older copy may be open, and without `-n` that is the one that would come to the front.
        Ok(Some(settled)) => {
            let options: &[&str] = if settled.is_new { &["-n"] } else { &[] };
            return quiet(after(process::id(), "/usr/bin/open", &settled.app, options).args(["--args", SETTLED])).spawn().is_ok();
        }
        Ok(None) => {}
        Err(error) => eprintln!("cannot put Memorie in Applications: {error:#}"),
    }
    let Ok(command) = crate::worker::command_line() else { return false };
    let Some(bundle) = exe.ancestors().nth(3).filter(|dir| dir.extension().is_some_and(|end| end == "app")) else { return false };
    brings(&command, ASK, BRING) && quiet(after(process::id(), "/usr/bin/open", bundle, &[]).args(["--args", UPDATED])).spawn().is_ok()
}

/// Whether a newer version got in place in time. When it did not, the command goes on by itself.
fn brings(exe: &Path, ask: Duration, whole: Duration) -> bool {
    let start = Instant::now();
    let mut run = Command::new(exe);
    let Ok(mut child) = quiet(run.args(["update", "--open"])).stdout(Stdio::piped()).spawn() else { return false };
    let Some(output) = child.stdout.take() else { return false };
    let (sender, steps) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            let _ = sender.send(line);
        }
        let _ = child.wait();
    });
    let (mut limit, mut is_installed) = (ask, false);
    // After the app, it brings the agents up to date, and then it ends.
    while let Ok(step) = steps.recv_timeout(limit.saturating_sub(start.elapsed())) {
        limit = whole;
        is_installed |= step == "installed";
    }
    is_installed
}

pub fn start() {
    thread::spawn(|| {
        loop {
            // Without the command, or in a place that cannot be replaced, there is nothing to update.
            if let Ok(exe) = crate::worker::command_line() {
                ask(&exe);
            }
            thread::sleep(EVERY);
        }
    });
}

/// Opens the app again as soon as this process has ended, so two never run at the same time.
pub fn reopen() -> Result<()> {
    let exe = env::current_exe()?;
    let bundle = exe.ancestors().nth(3).filter(|dir| dir.extension().is_some_and(|end| end == "app"));
    let mut run = match bundle {
        Some(bundle) => after(process::id(), "/usr/bin/open", bundle, &[]),
        None => Command::new(&exe),
    };
    quiet(&mut run).spawn().context("cannot open the app again")?;
    Ok(())
}

/// Waits up to ten seconds for a process to end, and then opens something with a program.
fn after(ends: u32, program: &str, target: &Path, options: &[&str]) -> Command {
    const WAIT: &str = "n=0; while kill -0 \"$0\" 2>/dev/null && [ $n -lt 100 ]; do sleep 0.1; n=$((n+1)); done; exec \"$@\"";
    let mut run = Command::new("/bin/sh");
    run.args(["-c", WAIT]).arg(ends.to_string()).arg(program).args(options).arg(target);
    run
}

/// Waits until it ends. True when it ended well.
fn ask(exe: &Path) -> bool {
    let mut run = Command::new(exe);
    quiet(run.args(["update", "--auto"])).status().is_ok_and(|status| status.success())
}

/// No terminal and no window, in a group of its own, so closing the app does not stop it halfway.
fn quiet(run: &mut Command) -> &mut Command {
    run.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(run, 0);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(run, CREATE_NO_WINDOW);
    }
    run
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};

    #[test]
    fn opens_again_only_after_the_other_process_ended() {
        let dir = tempfile::tempdir().unwrap();
        let place = dir.path().join("My App.app");
        let mut old = Command::new("/bin/sleep").arg("5").spawn().unwrap();
        let mut waiting = quiet(&mut after(old.id(), "/bin/mkdir", &place, &["-p"])).spawn().unwrap();
        thread::sleep(Duration::from_millis(400));
        assert!(!place.exists());
        old.kill().unwrap();
        old.wait().unwrap();
        assert!(waiting.wait().unwrap().success() && place.is_dir());
    }

    #[test]
    fn the_window_waits_only_for_a_new_version_that_comes_in_time() {
        let dir = tempfile::tempdir().unwrap();
        // Wide enough for a computer that is busy: a new script can take a second to start.
        let (ask, whole) = (Duration::from_secs(3), Duration::from_secs(6));
        let tried = |name: &str, script: &str| {
            let exe = dir.path().join(name);
            fs::write(&exe, format!("#!/bin/sh\n{script}\n")).unwrap();
            fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
            let start = Instant::now();
            (brings(&exe, ask, whole), start.elapsed())
        };
        assert!(!brings(&dir.path().join("missing"), ask, whole));
        thread::scope(|scope| {
            scope.spawn(|| {
                // Up to date, or without a connection.
                let (is_new, took) = tried("same", "exit 0");
                assert!(!is_new && took < ask, "{took:?}");
            });
            scope.spawn(|| {
                let (is_new, took) = tried("new", "[ \"$*\" = 'update --open' ] && echo newer && sleep 3.5 && echo installed && sleep 0.3");
                assert!(is_new && took > ask && took < whole, "{took:?}");
            });
            // No answer yet, and a long download: the window opens and the command goes on.
            for (name, script, limit) in [("late", "sleep 5; echo newer; echo installed", ask), ("long", "echo newer; sleep 8; echo installed", whole)] {
                let (tried, dir) = (&tried, &dir);
                scope.spawn(move || {
                    let (is_new, took) = tried(name, &format!("{script}; echo done > \"$0.end\""));
                    let end = dir.path().join(format!("{name}.end"));
                    assert!(!is_new && took >= limit && !end.exists(), "{name}: {took:?}");
                    let start = Instant::now();
                    while !end.exists() && start.elapsed() < Duration::from_secs(20) {
                        thread::sleep(Duration::from_millis(50));
                    }
                    assert!(end.exists(), "{name} was stopped");
                });
            }
        });
    }

    #[test]
    fn runs_the_command_quietly_and_survives_without_it() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("memorie");
        assert!(!ask(&exe));
        fs::write(&exe, "#!/bin/sh\necho \"$@\" > \"$0.said\"\n").unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(ask(&exe));
        assert_eq!(fs::read_to_string(dir.path().join("memorie.said")).unwrap(), "update --auto\n");
    }
}
