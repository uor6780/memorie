//! Copies text with the tool each system already has.

use anyhow::{Context, Result, bail, ensure};
use std::{
    io::Write,
    process::{Command, Stdio},
};

const TOOLS: &[&[&str]] = if cfg!(target_os = "macos") {
    &[&["/usr/bin/pbcopy"]]
} else if cfg!(windows) {
    &[&["clip.exe"]]
} else {
    &[&["wl-copy"], &["xclip", "-selection", "clipboard"], &["xsel", "-ib"]]
};

pub fn copy(text: &str) -> Result<()> {
    for tool in TOOLS {
        let started = Command::new(tool[0])
            .args(&tool[1..])
            .env("LC_CTYPE", "UTF-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = started else { continue };
        let mut input = child.stdin.take().context("cannot copy")?;
        // clip.exe only reads other alphabets as UTF-16.
        let bytes = if cfg!(windows) {
            "\u{feff}".encode_utf16().chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect()
        } else {
            text.as_bytes().to_vec()
        };
        input.write_all(&bytes)?;
        drop(input);
        ensure!(child.wait()?.success(), "Could not copy to the clipboard");
        return Ok(());
    }
    bail!("Install wl-clipboard or xclip to copy")
}
