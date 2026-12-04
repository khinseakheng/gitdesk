SELECT scope_type,scope_id,key,value_json FROM preference_values
WHERE (scope_type='application' AND scope_id='application') OR (scope_type='profile' AND scope_id=?1)
ORDER BY CASE scope_type WHEN 'application' THEN 0 ELSE 1 END
