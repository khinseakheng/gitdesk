SELECT CAST(r.id AS TEXT) FROM repositories r
JOIN settings s ON s.key='active_repo_id' AND s.value=CAST(r.id AS TEXT)
WHERE r.opened=1
