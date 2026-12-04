INSERT INTO settings(key,value)
SELECT 'active_repo_id',CAST(id AS TEXT) FROM repositories WHERE id=?1 AND opened=1
ON CONFLICT(key) DO UPDATE SET value=excluded.value
