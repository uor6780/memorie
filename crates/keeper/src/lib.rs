//! Finds things to tidy in a project's memory, and applies them on request.
//!
//! The Keeper only changes notes and closes errors that are proved gone. It never touches project files.

mod auto;
mod claude;
mod findings;
mod run;
pub mod text;

pub use auto::{auto, is_auto, last_auto, set_auto};
pub use claude::Claude;
pub use findings::{Finding, findings};
pub use run::{KeeperReport, RunOpts, run, run_with, undo};
