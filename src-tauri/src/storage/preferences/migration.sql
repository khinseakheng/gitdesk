-- Additive v2 migration. Keep the original settings table and unknown keys intact.
CREATE TABLE IF NOT EXISTS preference_profiles (id TEXT PRIMARY KEY, name TEXT NOT NULL);
INSERT OR IGNORE INTO preference_profiles(id,name) VALUES('default','Default');
CREATE TABLE IF NOT EXISTS preference_revision (
  singleton INTEGER PRIMARY KEY CHECK(singleton=1), revision INTEGER NOT NULL DEFAULT 0 CHECK(revision>=0)
);
INSERT OR IGNORE INTO preference_revision(singleton,revision) VALUES(1,0);
CREATE TABLE IF NOT EXISTS preference_values (
  scope_type TEXT NOT NULL CHECK(scope_type IN ('application','profile')),
  scope_id TEXT NOT NULL,
  key TEXT NOT NULL,
  value_json TEXT NOT NULL CHECK(json_valid(value_json)),
  PRIMARY KEY(scope_type,scope_id,key),
  CHECK((scope_type='application' AND scope_id='application') OR (scope_type='profile' AND length(scope_id)>0))
);

PRAGMA user_version=2;
