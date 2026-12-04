"""Validate actual desktop schema against SQLite, without touching application data."""
import pathlib
import sqlite3
import tempfile
import unittest

SCHEMA = pathlib.Path('src-tauri/src/migration.sql').read_text()


class StorageTests(unittest.TestCase):
    def test_idempotent_migration_and_persistent_registry(self):
        with tempfile.TemporaryDirectory(prefix='gitdesk-storage-') as directory:
            path = pathlib.Path(directory) / 'state.sqlite3'
            with sqlite3.connect(path) as db:
                db.executescript(SCHEMA)
                db.execute("INSERT INTO repositories(path, trusted, favorite) VALUES(?,1,1)", ('/tmp/日本 repo',))
                db.commit()
                db.executescript(SCHEMA)
                self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0], 1)
            with sqlite3.connect(path) as db:
                self.assertEqual(db.execute('SELECT path,trusted,favorite,opened FROM repositories').fetchone(), ('/tmp/日本 repo', 1, 1, 1))
                self.assertEqual(db.execute('PRAGMA integrity_check').fetchone()[0], 'ok')

    def test_unique_paths_and_boolean_constraints(self):
        with sqlite3.connect(':memory:') as db:
            db.executescript(SCHEMA)
            db.execute("INSERT INTO repositories(path) VALUES('/tmp/repo')")
            with self.assertRaises(sqlite3.IntegrityError):
                db.execute("INSERT INTO repositories(path) VALUES('/tmp/repo')")
            with self.assertRaises(sqlite3.IntegrityError):
                db.execute("UPDATE repositories SET trusted=2")


QUERIES = pathlib.Path('src-tauri/src/storage/queries')

def query(name):
    return (QUERIES / (name + '.sql')).read_text()


class SessionStorageTests(unittest.TestCase):
    def connect(self, path=':memory:'):
        db = sqlite3.connect(path)
        db.executescript(SCHEMA)
        self.addCleanup(db.close)
        return db

    def open_repo(self, db, path):
        db.execute(query('open'), {'1': path})
        return db.execute('SELECT id FROM repositories WHERE path=?', (path,)).fetchone()[0]

    def active(self, db):
        result = db.execute(query('active')).fetchone()
        return result[0] if result else None

    def close_repo(self, db, repo_id):
        with db:
            db.execute(query('close'), {'1': repo_id})
            db.execute(query('clear_closed_active'), {'1': str(repo_id)})

    def test_restore_active_open_tabs_and_closed_recents_after_reconnect(self):
        with tempfile.TemporaryDirectory(prefix='gitdesk-session-') as directory:
            path = pathlib.Path(directory) / 'state.sqlite3'
            db = self.connect(path)
            active = self.open_repo(db, '/tmp/active 日本')
            closed = self.open_repo(db, '/tmp/closed')
            db.execute('UPDATE repositories SET favorite=1,trusted=1 WHERE id=?', (closed,))
            db.execute(query('select'), {'1': active})
            self.close_repo(db, closed)
            db.commit()
            restored = self.connect(path)
            self.assertEqual(self.active(restored), str(active))
            rows = {row[0]: row for row in restored.execute(query('list'))}
            self.assertEqual(len(rows), 2)
            self.assertEqual(rows[active][4], 1)
            self.assertEqual(rows[closed][2:], (1, 1, 0))

    def test_reopen_keeps_identity_trust_and_favorite(self):
        db = self.connect()
        original = self.open_repo(db, '/tmp/project')
        db.execute('UPDATE repositories SET favorite=1,trusted=1 WHERE id=?', (original,))
        self.close_repo(db, original)
        self.assertEqual(self.open_repo(db, '/tmp/project'), original)
        row = db.execute(query('list')).fetchone()
        self.assertEqual(row[2:], (1, 1, 1))

    def test_close_active_returns_home_but_retains_recent(self):
        db = self.connect()
        repo = self.open_repo(db, '/tmp/project')
        db.execute(query('select'), {'1': repo})
        self.close_repo(db, repo)
        self.assertIsNone(self.active(db))
        self.assertEqual(db.execute(query('list')).fetchone()[4], 0)
        self.assertEqual(db.execute('SELECT count(*) FROM repositories').fetchone()[0], 1)

    def test_closed_unknown_ids_cannot_replace_active_selection(self):
        db = self.connect()
        active = self.open_repo(db, '/tmp/active')
        closed = self.open_repo(db, '/tmp/closed')
        self.close_repo(db, closed)
        db.execute(query('select'), {'1': active})
        for invalid in (closed, 99999):
            self.assertEqual(db.execute(query('select'), {'1': invalid}).rowcount, 0)
            self.assertEqual(self.active(db), str(active))

    def test_home_is_preserved_and_closing_inactive_does_not_change_selection(self):
        db = self.connect()
        active = self.open_repo(db, '/tmp/active')
        other = self.open_repo(db, '/tmp/other')
        db.execute(query('select'), {'1': active})
        self.close_repo(db, other)
        self.assertEqual(self.active(db), str(active))
        db.execute(query('home'))
        self.assertIsNone(self.active(db))
        self.assertEqual(db.execute('SELECT opened FROM repositories WHERE id=?', (active,)).fetchone()[0], 1)

    def test_missing_directory_does_not_remove_session_or_favorite(self):
        db = self.connect()
        with tempfile.TemporaryDirectory(prefix='gitdesk-missing-') as directory:
            repo = self.open_repo(db, directory)
            db.execute('UPDATE repositories SET favorite=1 WHERE id=?', (repo,))
            db.execute(query('select'), {'1': repo})
        self.assertFalse(pathlib.Path(directory).is_dir())
        self.assertEqual(self.active(db), str(repo))
        row = db.execute(query('list')).fetchone()
        self.assertEqual(row[3:], (1, 1))

    def test_partial_close_transaction_rolls_back(self):
        db = self.connect()
        repo = self.open_repo(db, '/tmp/project')
        db.execute(query('select'), {'1': repo})
        db.commit()
        with self.assertRaises(RuntimeError):
            with db:
                db.execute(query('close'), {'1': repo})
                raise RuntimeError('simulate failed update before clearing selection')
        self.assertEqual(self.active(db), str(repo))
        self.assertEqual(db.execute(query('list')).fetchone()[4], 1)


if __name__ == '__main__':
    unittest.main()
