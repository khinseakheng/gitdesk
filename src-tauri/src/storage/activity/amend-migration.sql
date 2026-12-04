CREATE TABLE operation_journal_v7 (
  id TEXT PRIMARY KEY,
  repo_id TEXT,
  worktree_id TEXT,
  kind TEXT NOT NULL CHECK(kind IN ('init','clone','fetch','stage','unstage','commit','amend')),
  state TEXT NOT NULL CHECK(state IN ('running','completed','failed','cancelled','needs_review','reviewed')),
  destination TEXT NOT NULL,
  pre_head TEXT,
  post_head TEXT,
  started_at INTEGER NOT NULL DEFAULT (unixepoch()),
  finished_at INTEGER,
  error_kind TEXT
);
INSERT INTO operation_journal_v7 SELECT * FROM operation_journal;
DROP TABLE operation_journal;
ALTER TABLE operation_journal_v7 RENAME TO operation_journal;
CREATE INDEX operation_journal_recent ON operation_journal(started_at DESC,id DESC);
PRAGMA user_version=7;
