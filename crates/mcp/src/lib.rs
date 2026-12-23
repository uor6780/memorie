//! MCP server over stdio, newline-delimited JSON-RPC.

mod client;
mod projects;
mod server;
mod tools;

pub use client::client_id;
pub use server::Server;
pub use tools::{guide, reference};

use anyhow::Result;
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    sync::mpsc::{self, RecvTimeoutError},
    thread,
};

/// Serves one project, or without `root` the one each client is working in.
pub fn serve(root: Option<&Path>) -> Result<()> {
    let server = match root {
        Some(root) => {
            anyhow::ensure!(
                root.is_dir(),
                "{} is not a folder; pass the project with --project",
                root.display()
            );
            Server::for_project(root)?
        }
        None => Server::for_any_project(),
    };
    pump(server, BufReader::new(std::io::stdin()), std::io::stdout().lock())
}

/// Answers every line of `input` until it ends. Nothing but protocol messages reaches `output`.
pub fn pump(
    mut server: Server,
    mut input: impl BufRead + Send + 'static,
    mut output: impl Write,
) -> Result<()> {
    // Lines are read apart, so a client that never answers a question cannot block the others.
    let (sender, lines) = mpsc::channel();
    thread::Builder::new().name("memorie-input".into()).spawn(move || {
        loop {
            let mut line = Vec::new();
            let read = input.read_until(b'\n', &mut line);
            let is_last = !matches!(read, Ok(length) if length > 0);
            if matches!(read, Ok(0)) || sender.send(read.map(|_| line)).is_err() || is_last {
                return;
            }
        }
    })?;
    loop {
        let next = match server.patience() {
            Some(time) => lines.recv_timeout(time),
            None => lines.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let ended = matches!(next, Err(RecvTimeoutError::Disconnected));
        let mut messages = Vec::new();
        match next {
            Ok(line) => {
                let line = line?;
                if !line.trim_ascii().is_empty() {
                    messages.extend(server.handle(&line));
                }
            }
            Err(_) => server.stop_waiting(),
        }
        messages.extend(server.take_messages());
        for message in messages {
            // One write, so a message never leaves in pieces.
            let sent = output
                .write_all(format!("{message}\n").as_bytes())
                .and_then(|()| output.flush());
            match sent {
                Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => return Ok(()),
                other => other?,
            }
        }
        if ended {
            return Ok(());
        }
    }
}
