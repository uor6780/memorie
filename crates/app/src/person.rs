//! The first name of whoever uses this computer, for the greeting on Home. It is asked for each time the app
//! runs and only goes to the page: it is never saved, printed or given to agents.

use std::{
    process::{Command, Stdio},
    sync::OnceLock,
};

const LONGEST: usize = 40;

/// Empty when the account has no real name.
pub fn first_name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        let login = answer(if cfg!(windows) { &["cmd", "/c", "echo %USERNAME%"] } else { &["id", "-un"] });
        full_name(&login).map_or_else(String::new, |full| first(&full, &login))
    })
}

fn full_name(login: &str) -> Option<String> {
    if cfg!(target_os = "macos") {
        Some(answer(&["id", "-F"]))
    } else if cfg!(windows) {
        let ask = "(Get-CimInstance Win32_UserAccount -Filter \"LocalAccount=True AND Name='$env:USERNAME'\").FullName";
        Some(answer(&["powershell", "-NoProfile", "-NonInteractive", "-Command", ask]))
    } else {
        // The fifth field starts with the full name; an office and telephones may follow.
        let account = answer(&["getent", "passwd", login]);
        Some(account.split(':').nth(4)?.split(',').next()?.to_owned())
    }
}

/// What a system command prints, or nothing.
fn answer(command: &[&str]) -> String {
    let mut run = Command::new(command[0]);
    run.args(&command[1..]).stdin(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut run, CREATE_NO_WINDOW);
    }
    let output = run.output().map(|output| output.stdout).unwrap_or_default();
    String::from_utf8_lossy(&output).trim().to_owned()
}

fn first(full: &str, login: &str) -> String {
    let name = full.split_whitespace().next().unwrap_or_default();
    let is_login = full.trim().eq_ignore_ascii_case(login) || name.eq(login);
    let is_name = name.chars().next().is_some_and(char::is_alphabetic) && name.chars().count() <= LONGEST;
    if is_name && !is_login { name.to_owned() } else { String::new() }
}

#[cfg(test)]
mod tests {
    use super::first;

    #[test]
    fn greets_by_first_name_and_never_by_login() {
        assert_eq!(first("Ada Lovelace", "alovelace"), "Ada");
        assert_eq!(first("  \u{c9}lodie  Martin ", "em"), "\u{c9}lodie");
        assert_eq!(first("Ada Lovelace", "ada"), "Ada");
        for (full, login) in [("", "ada"), ("ada", "ada"), ("Ada", "ada"), ("&", "ada"), ("1001", "x"), ("  ", "x")] {
            assert_eq!(first(full, login), "", "{full:?}");
        }
    }
}
