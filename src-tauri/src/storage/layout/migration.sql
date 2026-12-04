CREATE TABLE IF NOT EXISTS layout_state (
 profile_id TEXT NOT NULL REFERENCES preference_profiles(id),
 workspace_id TEXT NOT NULL,
 window_id TEXT NOT NULL,
 state_json TEXT NOT NULL CHECK(json_valid(state_json)),
 revision INTEGER NOT NULL CHECK(revision>0),
 PRIMARY KEY(profile_id,workspace_id,window_id)
);
PRAGMA user_version=4;
