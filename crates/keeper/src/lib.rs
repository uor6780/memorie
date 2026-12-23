//! Finds things to tidy in a project's memory, and applies them on request.
//!
//! The Keeper only ever changes notes. It never touches project files.

mod claude;
mod findings;
mod run;
pub mod text;

pub use claude::Claude;
pub use findings::{Finding, findings};
pub use run::{KeeperReport, RunOpts, run, run_with, undo};
