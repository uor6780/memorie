//! Light or dark, once the person has chosen. Without a choice the app follows the system.

use anyhow::{Context, Result};
use std::{fs, io::Write, path::Path, process};
use tao::window::Theme;

const FILE: &str = "app-theme.txt";

/// Nothing when there is no choice, or none that can be read.
pub fn chosen() -> Option<Theme> {
    read(&store::data_dir().ok()?)
}

pub fn choose(theme: Theme) -> Result<()> {
    save(&store::data_dir()?, theme).context("Your choice of light or dark could not be saved")
}

fn read(dir: &Path) -> Option<Theme> {
    match fs::read_to_string(dir.join(FILE)).ok()?.trim() {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        _ => None,
    }
}

fn save(dir: &Path, theme: Theme) -> Result<()> {
    store::private_dir(dir)?;
    let draft = dir.join(format!("{FILE}.{}.tmp", process::id()));
    let mut out = fs::File::create(&draft)?;
    out.write_all(if theme == Theme::Dark { b"dark\n" } else { b"light\n" })?;
    out.sync_all()?;
    Ok(fs::rename(&draft, dir.join(FILE))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_kept_and_a_damaged_one_follows_the_system() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()), None);
        for theme in [Theme::Dark, Theme::Light] {
            save(dir.path(), theme).unwrap();
            assert_eq!(read(dir.path()), Some(theme));
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        for damaged in [&b""[..], b"blue", b"\xff\xfe"] {
            fs::write(dir.path().join(FILE), damaged).unwrap();
            assert_eq!(read(dir.path()), None);
        }
    }
}
