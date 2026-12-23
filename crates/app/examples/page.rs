//! Prints what the page receives, for `ui/test/live.mjs`: the projects of `MEMORIE_HOME` as `data.js`, and
//! again, with the pending notices, for each line of input. A line with a message of the page is applied first.

use app::command::{Command, parse};
use std::io::{BufRead, stdin};
use store::{Store, registry};

fn main() -> anyhow::Result<()> {
    println!("{}", app::page_data(&registry::list()?, "").replace('\n', " "));
    for line in stdin().lock().lines() {
        if let Some(Command::NoticeSeen { project, notice }) = parse(&line?) {
            Store::open(&app::command::registered(&project)?.root)?.notice_seen(notice)?;
        }
        let projects = registry::list()?;
        let mut out = format!(
            "window.memorieUpdate({});window.memorieConnect({});",
            app::export(&projects),
            app::script(&app::connect_data())
        );
        for project in &projects {
            for notice in Store::open(&project.root)?.notices_pending()? {
                out += &app::notice(project, &notice);
            }
        }
        println!("{out}");
    }
    Ok(())
}
