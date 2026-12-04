UPDATE operation_journal SET state=?2,post_head=?3,error_kind=?4,repo_id=COALESCE(?5,repo_id),worktree_id=COALESCE(?5,worktree_id),finished_at=unixepoch()
WHERE id=?1 AND state='running'
