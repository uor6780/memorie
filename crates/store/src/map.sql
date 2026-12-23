-- subject is 'project', 'folder:<path>' or 'file:<path>'. hash is the file's when it was described.
CREATE TABLE purposes (
  subject TEXT PRIMARY KEY,
  purpose TEXT NOT NULL,
  keywords TEXT NOT NULL DEFAULT '',
  author TEXT NOT NULL,
  ts INTEGER NOT NULL,
  hash TEXT NOT NULL DEFAULT ''
) WITHOUT ROWID;

CREATE TABLE relations (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  src TEXT NOT NULL,
  dst TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (
    kind IN ('uses', 'tests', 'configures', 'documents', 'stores', 'triggers', 'related')
  ),
  why TEXT NOT NULL DEFAULT '',
  author TEXT NOT NULL,
  ts INTEGER NOT NULL,
  UNIQUE (src, dst, kind)
);
CREATE INDEX relations_dst ON relations (dst);

-- steps is a JSON list of {path, does}.
CREATE TABLE flows (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL UNIQUE,
  steps TEXT NOT NULL,
  why TEXT,
  author TEXT NOT NULL,
  ts INTEGER NOT NULL
);
