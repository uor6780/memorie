//! MCP server over stdio, newline-delimited JSON-RPC.

mod batch;
mod client;
mod projects;
mod server;
mod tools;
mod update;

pub use client::client_id;
pub use server::Server;
pub use tools::{guide, reference};

use update::{Program, Successor};

use anyhow::Result;
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    sync::mpsc::{self, Receiver, RecvTimeoutError},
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
    let lines = read(BufReader::new(std::io::stdin()))?;
    // The output is free again when this returns, and the new program can write to it.
    let successor = converse(server, &lines, std::io::stdout().lock(), Program::current())?;
    match successor {
        Some((successor, line)) => successor.relay(&line, &lines),
        None => Ok(()),
    }
}

/// Answers every line of `input` until it ends. Nothing but protocol messages reaches `output`.
pub fn pump(server: Server, input: impl BufRead + Send + 'static, output: impl Write) -> Result<()> {
    converse(server, &read(input)?, output, None).map(|_| ())
}

type Lines = Receiver<std::io::Result<Vec<u8>>>;

/// Lines are read apart, so a client that never answers a question cannot block the others.
fn read(mut input: impl BufRead + Send + 'static) -> Result<Lines> {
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
    Ok(lines)
}

/// Ends with the input, or with the updated program that goes on and the line it has to answer first.
fn converse(
    mut server: Server,
    lines: &Lines,
    mut output: impl Write,
    mut program: Option<Program>,
) -> Result<Option<(Successor, Vec<u8>)>> {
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
                    // Not while the client owes an answer to a question of this server.
                    if server.patience().is_none()
                        && let Some(successor) = program.as_mut().and_then(|program| program.successor(server.hello()))
                    {
                        return Ok(Some((successor, line)));
                    }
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
                Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => return Ok(None),
                other => other?,
            }
        }
        if ended {
            return Ok(None);
        }
    }
}
