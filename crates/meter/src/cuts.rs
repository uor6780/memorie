//! How long the command outputs that Memorie shortened were. A transcript only has what was shown; the hook
//! notes both sizes in the memory of the project.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, OpenFlags};

/// Claude Code itself replaces an output longer than this with its beginning, so without Memorie a long
/// one would not have been sent whole either.
const SHOWN_WHOLE: usize = 29_000;
/// Claude Code drops spaces at the ends of an output.
const TRIMMED: usize = 16;

/// Original and shown characters of each output, by chat.
#[derive(Debug, Default)]
pub struct Cuts(HashMap<String, Vec<(usize, usize)>>);

impl Cuts {
    /// Reads them from every project. A memory that cannot be read has none.
    pub fn read(data: &Path) -> Self {
        let mut cuts = Self::default();
        for project in std::fs::read_dir(data.join("projects")).into_iter().flatten().flatten() {
            let _ = cuts.add(&project.path().join("memory.db"));
        }
        cuts
    }

    fn add(&mut self, file: &Path) -> rusqlite::Result<()> {
        if !file.is_file() {
            return Ok(());
        }
        let memory = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        memory.busy_timeout(std::time::Duration::from_millis(500))?;
        let mut query = memory.prepare("SELECT session, chars_in, chars_out FROM usage WHERE kind = 'condense'")?;
        let rows = query.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?)))?;
        for (chat, whole, shown) in rows.flatten() {
            self.note(&chat, whole.max(0) as usize, shown.max(0) as usize);
        }
        Ok(())
    }

    pub fn note(&mut self, chat: &str, whole: usize, shown: usize) {
        self.0.entry(chat.to_string()).or_default().push((whole, shown));
    }

    /// Characters that were not sent of an output that shows `shown`. 0 if nobody noted its size.
    pub fn cut(&self, chat: &str, shown: usize) -> usize {
        let noted = self.0.get(chat).into_iter().flatten();
        // Between two with the same length, the one that saved less.
        let closest = noted.map(|(whole, out)| (out.abs_diff(shown), *whole)).filter(|(far, _)| *far <= TRIMMED).min();
        closest.map_or(0, |(_, whole)| if whole < SHOWN_WHOLE { whole.saturating_sub(shown) } else { 0 })
    }
}
