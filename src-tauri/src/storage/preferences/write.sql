INSERT INTO preference_values(scope_type,scope_id,key,value_json) VALUES(?1,?2,?3,?4)
ON CONFLICT(scope_type,scope_id,key) DO UPDATE SET value_json=excluded.value_json
