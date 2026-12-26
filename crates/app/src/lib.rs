//! Turns the memory of each project into what the interface draws.

pub mod command;
mod export;
mod forget;
mod notice;
mod person;

pub use export::{connect_data, connect_text, export, homely, measured, page_data, read, script};
pub use forget::forget;
pub use notice::notice;
pub use person::first_name;
