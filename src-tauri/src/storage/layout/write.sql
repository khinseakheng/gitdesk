INSERT INTO layout_state(profile_id,workspace_id,window_id,state_json,revision)
SELECT ?1,?2,?3,?4,1
WHERE ?5=0 OR EXISTS(SELECT 1 FROM layout_state WHERE profile_id=?1 AND workspace_id=?2 AND window_id=?3 AND revision=?5)
ON CONFLICT(profile_id,workspace_id,window_id) DO UPDATE SET state_json=excluded.state_json,revision=layout_state.revision+1 WHERE layout_state.revision=?5
