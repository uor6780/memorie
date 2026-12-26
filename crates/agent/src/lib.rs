//! Connects coding agents to Memorie: their configuration, their hooks and the file bridge.

mod begin;
pub mod carry;
mod catch_up;
mod clients;
mod computer;
mod connect;
pub mod faults;
mod handoff;
mod helpers;
mod hook;
mod install;
mod join;
mod jsonc;
mod launch;
mod path;
mod relay;
pub mod note;
mod options;
mod repair;
mod savings;
mod slips;
pub mod state;
mod tools;
mod transcript;
mod warned;
pub mod words;

pub use clients::{Client, Scope, after_connect, clients, connect, disconnect, manual, status};
pub use begin::{by_hand, on_page, tidy_apart};
pub use hook::{handle, handle_part};
pub use launch::launch;
pub use install::{Installed, SetUp, install, install_with, installed, savings, set_up, uninstall};
pub use repair::{problems, repair};
pub use savings::Savings;
pub use path::{command_name, link_command};
pub use join::{check_place, check_root, command, find_client, install_launcher, is_copy, kept_newer, launcher, launchers, newer_app};
pub use options::{ConnectOption, Kind, Manual, connect_options};

use anyhow::{Error, bail};
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

/// The agents whose hooks Memorie understands. Authors and clients are open strings instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Claude,
    Codex,
}

impl Agent {
    pub const ALL: [Agent; 2] = [Agent::Claude, Agent::Codex];

    pub fn as_str(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
        }
    }
}

impl AsRef<str> for Agent {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for Agent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Agent {
    type Err = Error;

    fn from_str(name: &str) -> Result<Self, Error> {
        match name {
            "claude" => Ok(Agent::Claude),
            "codex" => Ok(Agent::Codex),
            _ => bail!("unknown agent '{name}' (use claude or codex)"),
        }
    }
}
