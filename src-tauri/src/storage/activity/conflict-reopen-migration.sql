CREATE TABLE operation_journal_v25 (
  id TEXT PRIMARY KEY,
  repo_id TEXT,
  worktree_id TEXT,
  kind TEXT NOT NULL CHECK(kind IN ('init','clone','fetch','stage','unstage','commit','amend','branch_create','branch_switch','branch_rename','branch_delete','branch_upstream','remote_config','remote_prune','fast_forward','push','remote_branch_delete','tag_push','tag_create','tag_delete','remote_tag_delete','tag_annotate','tag_move','conflict_reopen','stage_hunk','unstage_hunk','stage_lines','unstage_lines')),
  state TEXT NOT NULL CHECK(state IN ('running','completed','failed','cancelled','needs_review','reviewed')),
  destination TEXT NOT NULL,
  pre_head TEXT,
  post_head TEXT,
  started_at INTEGER NOT NULL DEFAULT (unixepoch()),
  finished_at INTEGER,
  error_kind TEXT
);
INSERT INTO operation_journal_v25 SELECT * FROM operation_journal;
DROP TABLE operation_journal;
ALTER TABLE operation_journal_v25 RENAME TO operation_journal;
CREATE INDEX operation_journal_recent ON operation_journal(started_at DESC,id DESC);
PRAGMA user_version=25;
