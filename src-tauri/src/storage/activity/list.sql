SELECT id,repo_id,worktree_id,kind,state,pre_head,post_head,started_at,finished_at,error_kind FROM operation_journal
WHERE (?1 IS NULL OR repo_id=?1) ORDER BY started_at DESC,id DESC LIMIT 200
