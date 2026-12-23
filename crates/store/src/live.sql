-- Files that left the project. What is known about them stays in its own table, hidden from every
-- reader until the file comes back. staled lists the notes that became stale when it left.
CREATE TABLE gone (
  path TEXT PRIMARY KEY,
  hash TEXT NOT NULL,
  edits INTEGER NOT NULL,
  last_author TEXT,
  last_change_ts INTEGER,
  last_change TEXT,
  staled TEXT NOT NULL,
  ts INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX gone_hash ON gone (hash);
CREATE INDEX files_hash ON files (hash);

CREATE TABLE notices (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  ts INTEGER NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('removed', 'moved', 'restored')),
  removed TEXT NOT NULL,
  moved TEXT NOT NULL,
  restored TEXT NOT NULL,
  seen INTEGER NOT NULL DEFAULT 0
);
