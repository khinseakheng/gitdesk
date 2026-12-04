"""Exercise production preference migration and SQL using isolated SQLite databases."""
import json
import pathlib
import sqlite3
import tempfile
import unittest

BASE = pathlib.Path('src-tauri/src/migration.sql').read_text()
ROOT = pathlib.Path('src-tauri/src/storage/preferences')
REGISTRY = json.loads(pathlib.Path('src/features/preferences/registry/settings.json').read_text())


def query(name):
    return (ROOT / (name + '.sql')).read_text()


class PreferenceStorageTests(unittest.TestCase):
    def connection(self, path=':memory:'):
        db = sqlite3.connect(path)
        self.addCleanup(db.close)
        db.executescript(BASE)
        db.executescript(query('migration'))
        return db

    def revision(self, db):
        return db.execute('SELECT revision FROM preference_revision WHERE singleton=1').fetchone()[0]

    def batch(self, db, revision, changes, scope='profile', scope_id='default'):
        with db:
            if db.execute(query('revision'), {'1': revision}).rowcount != 1:
                raise ValueError('RevisionConflict')
            for key, value in changes:
                if value is None:
                    db.execute(query('reset'), {'1': scope, '2': scope_id, '3': key})
                else:
                    db.execute(query('write'), {'1': scope, '2': scope_id, '3': key, '4': json.dumps(value)})

    def effective(self, db, profile='default'):
        values = {d['key']: d['default'] for d in REGISTRY['settings']}
        for scope, scope_id, key, raw in db.execute(query('read'), {'1': profile}):
            if key in values:
                values[key] = json.loads(raw)
        return values

    def test_migration_preserves_legacy_and_unknown_keys(self):
        db = self.connection()
        db.execute("INSERT INTO settings(key,value) VALUES('future.unknown','keep')")
        db.execute("INSERT INTO repositories(path,trusted,favorite,opened) VALUES('/tmp/preserved-repo',1,1,0)")
        self.batch(db, 0, [('future.preference', {'not_executed': '<script>'})])
        db.executescript(query('migration'))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0], 2)
        self.assertEqual(self.revision(db), 1)
        self.assertEqual(db.execute('SELECT value FROM settings').fetchone()[0], 'keep')
        self.assertEqual(db.execute('SELECT path,trusted,favorite,opened FROM repositories').fetchone(), ('/tmp/preserved-repo',1,1,0))
        self.assertEqual(db.execute('SELECT key FROM preference_values').fetchone()[0], 'future.preference')
        self.assertNotIn('future.preference', self.effective(db))

    def test_values_and_revision_survive_database_restart(self):
        with tempfile.TemporaryDirectory(prefix='gitdesk-prefs-') as directory:
            path = pathlib.Path(directory) / 'preferences.sqlite3'
            db = self.connection(path)
            self.batch(db, 0, [('appearance.mode', 'light'), ('appearance.scale', 125)])
            other = sqlite3.connect(path)
            self.addCleanup(other.close)
            self.assertEqual(self.revision(other), 1)
            self.assertEqual(self.effective(other)['appearance.mode'], 'light')
            self.assertEqual(other.execute('PRAGMA integrity_check').fetchone()[0], 'ok')

    def test_profile_override_and_reset_restore_application(self):
        db = self.connection()
        self.batch(db, 0, [('appearance.mode', 'light')], 'application', 'application')
        self.batch(db, 1, [('appearance.mode', 'dark')])
        self.assertEqual(self.effective(db)['appearance.mode'], 'dark')
        self.batch(db, 2, [('appearance.mode', None)])
        self.assertEqual(self.effective(db)['appearance.mode'], 'light')

    def test_profile_reads_are_isolated(self):
        db = self.connection()
        db.execute("INSERT INTO preference_profiles(id,name) VALUES('work','Work')")
        db.commit()
        self.batch(db, 0, [('appearance.mode', 'light')], 'profile', 'work')
        self.assertEqual(self.effective(db, 'work')['appearance.mode'], 'light')
        self.assertEqual(self.effective(db, 'default')['appearance.mode'], 'dark')

    def test_stale_writer_rolls_back_every_change(self):
        db = self.connection()
        self.batch(db, 0, [('appearance.mode', 'light')])
        with self.assertRaisesRegex(ValueError, 'RevisionConflict'):
            self.batch(db, 0, [('appearance.mode', 'dark'), ('appearance.scale', 150)])
        self.assertEqual(self.effective(db)['appearance.mode'], 'light')
        self.assertEqual(self.effective(db)['appearance.scale'], 100)
        self.assertEqual(self.revision(db), 1)

    def test_separate_connections_cannot_lose_a_concurrent_update(self):
        with tempfile.TemporaryDirectory(prefix='gitdesk-prefs-cas-') as directory:
            path = pathlib.Path(directory) / 'state.sqlite3'
            first = self.connection(path)
            second = sqlite3.connect(path)
            self.addCleanup(second.close)
            expected_first = self.revision(first)
            expected_second = self.revision(second)
            self.batch(first, expected_first, [('appearance.mode', 'light')])
            with self.assertRaisesRegex(ValueError, 'RevisionConflict'):
                self.batch(second, expected_second, [('appearance.mode', 'dark')])
            self.assertEqual(self.effective(second)['appearance.mode'], 'light')
            self.assertEqual(self.revision(second), 1)

    def test_storage_failure_rolls_back_revision_and_prior_writes(self):
        db = self.connection()
        db.execute("CREATE TRIGGER simulate_disk_failure BEFORE INSERT ON preference_values WHEN NEW.key='appearance.scale' BEGIN SELECT RAISE(ABORT,'simulated storage failure'); END")
        db.commit()
        with self.assertRaises(sqlite3.IntegrityError):
            self.batch(db, 0, [('appearance.mode', 'light'), ('appearance.scale', 120)])
        self.assertEqual(self.revision(db), 0)
        self.assertEqual(self.effective(db)['appearance.mode'], 'dark')

    def test_invalid_json_and_scope_are_rejected_by_sqlite(self):
        db = self.connection()
        for scope, scope_id, raw in [('repository', 'repo', '1'), ('application', 'wrong', '1'), ('profile', 'default', '{bad')]:
            with self.assertRaises(sqlite3.IntegrityError):
                db.execute(query('write'), {'1': scope, '2': scope_id, '3': 'appearance.scale', '4': raw})


if __name__ == '__main__':
    unittest.main()
