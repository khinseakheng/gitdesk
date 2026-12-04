INSERT INTO repositories(path) VALUES(?1)
ON CONFLICT(path) DO UPDATE SET opened=1,last_opened=unixepoch()
