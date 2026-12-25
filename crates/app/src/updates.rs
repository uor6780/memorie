//! Asks the command line next to the app to bring the newest version. It decides by itself whether it is time,
//! and says nothing.

use anyhow::{Context, Result};
use std::{
    env,
    path::Path,
    process::{self, Command, Stdio},
    thread,
    time::Duration,
};

const EVERY: Duration = Duration::from_secs(4 * 60 * 60);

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
        Some(bundle) => after(process::id(), "/usr/bin/open", bundle),
        None => Command::new(&exe),
    };
    quiet(&mut run).spawn().context("cannot open the app again")?;
    Ok(())
}

/// Waits up to ten seconds for a process to end, and then opens something with a program.
fn after(ends: u32, program: &str, target: &Path) -> Command {
    const WAIT: &str = "n=0; while kill -0 \"$0\" 2>/dev/null && [ $n -lt 100 ]; do sleep 0.1; n=$((n+1)); done; exec \"$1\" \"$2\"";
    let mut run = Command::new("/bin/sh");
    run.args(["-c", WAIT]).arg(ends.to_string()).arg(program).arg(target);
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
        let mut waiting = quiet(&mut after(old.id(), "/bin/mkdir", &place)).spawn().unwrap();
        thread::sleep(Duration::from_millis(400));
        assert!(!place.exists());
        old.kill().unwrap();
        old.wait().unwrap();
        assert!(waiting.wait().unwrap().success() && place.is_dir());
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
