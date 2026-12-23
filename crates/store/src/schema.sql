CREATE TABLE files (
  path TEXT PRIMARY KEY,
  hash TEXT NOT NULL DEFAULT '',
  size INTEGER NOT NULL DEFAULT 0,
  mtime INTEGER NOT NULL DEFAULT 0,
  tokens INTEGER NOT NULL DEFAULT 0,
  summary TEXT NOT NULL DEFAULT '',
  edits INTEGER NOT NULL DEFAULT 0,
  last_author TEXT,
  last_change_ts INTEGER,
  last_change TEXT
) WITHOUT ROWID;

CREATE TABLE chunks (
  id INTEGER PRIMARY KEY,
  kind TEXT NOT NULL CHECK (kind IN ('file', 'note', 'chat', 'error')),
  ref TEXT NOT NULL,
  path TEXT,
  title TEXT NOT NULL,
  line_start INTEGER,
  body TEXT NOT NULL
);
CREATE INDEX chunks_ref ON chunks (kind, ref);
CREATE INDEX chunks_path ON chunks (path);

-- The text lives in chunks; this only holds the index. rowid = chunks.id.
CREATE VIRTUAL TABLE chunks_fts USING fts5 (
  title, path_terms, body,
  content = '', contentless_delete = 1,
  tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TABLE links (
  src TEXT NOT NULL,
  dst TEXT NOT NULL,
  PRIMARY KEY (src, dst)
) WITHOUT ROWID;
CREATE INDEX links_dst ON links (dst);

CREATE TABLE sessions (
  id TEXT PRIMARY KEY,
  agent TEXT NOT NULL,
  started INTEGER NOT NULL,
  last_seen INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE events (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  session TEXT NOT NULL,
  agent TEXT NOT NULL,
  ts INTEGER NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('prompt', 'reply', 'tool')),
  tool TEXT,
  path TEXT,
  title TEXT NOT NULL,
  body TEXT NOT NULL
);
CREATE INDEX events_session ON events (session, id);

CREATE TABLE notes (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  kind TEXT NOT NULL CHECK (kind IN ('decision', 'finding', 'failed_attempt', 'todo')),
  text TEXT NOT NULL,
  why TEXT,
  keywords TEXT NOT NULL DEFAULT '',
  evidence TEXT,
  author TEXT NOT NULL,
  session TEXT,
  ts INTEGER NOT NULL,
  status TEXT NOT NULL DEFAULT 'current' CHECK (status IN ('current', 'stale', 'superseded')),
  verified INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX notes_status ON notes (status, ts);

CREATE TABLE note_files (
  note_id INTEGER NOT NULL REFERENCES notes (id) ON DELETE CASCADE,
  path TEXT NOT NULL,
  hash TEXT NOT NULL DEFAULT '',
  PRIMARY KEY (note_id, path)
) WITHOUT ROWID;
CREATE INDEX note_files_path ON note_files (path);

CREATE TABLE errors (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  fingerprint TEXT NOT NULL UNIQUE,
  message TEXT NOT NULL,
  path TEXT,
  line INTEGER,
  command TEXT NOT NULL,
  first_ts INTEGER NOT NULL,
  last_ts INTEGER NOT NULL,
  seen INTEGER NOT NULL DEFAULT 1,
  status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'closed')),
  reopened INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX errors_status ON errors (status, last_ts);

CREATE TABLE runs (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  session TEXT NOT NULL,
  command TEXT NOT NULL,
  ok INTEGER,
  ts INTEGER NOT NULL
);
CREATE INDEX runs_session ON runs (session, id);

CREATE TABLE edits (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  session TEXT NOT NULL,
  agent TEXT NOT NULL,
  path TEXT NOT NULL,
  ts INTEGER NOT NULL
);
CREATE INDEX edits_session ON edits (session, id);
CREATE INDEX edits_path ON edits (path, id);

CREATE TABLE sent (
  session TEXT NOT NULL,
  item TEXT NOT NULL,
  PRIMARY KEY (session, item)
) WITHOUT ROWID;

CREATE TABLE gates (
  session TEXT NOT NULL,
  turn TEXT NOT NULL,
  PRIMARY KEY (session, turn)
) WITHOUT ROWID;

CREATE TABLE usage (
  ts INTEGER NOT NULL,
  session TEXT NOT NULL,
  kind TEXT NOT NULL,
  chars_in INTEGER NOT NULL,
  chars_out INTEGER NOT NULL
);

-- undo holds the JSON the Keeper needs to put things back.
CREATE TABLE keeper_runs (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  ts INTEGER NOT NULL,
  agent TEXT,
  status TEXT NOT NULL,
  report TEXT NOT NULL DEFAULT '',
  undo TEXT NOT NULL DEFAULT ''
);
