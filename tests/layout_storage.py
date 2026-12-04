"""Exercise production layout SQL against real SQLite connections."""
import json
import pathlib
import sqlite3
import tempfile
import unittest

ROOT = pathlib.Path('src-tauri/src/storage')


def sql(name):
    return (ROOT / 'layout' / (name + '.sql')).read_text()


class LayoutTests(unittest.TestCase):
    def connect(self, path=':memory:'):
        db = sqlite3.connect(path)
        self.addCleanup(db.close)
        db.execute('PRAGMA foreign_keys=ON')
        db.executescript(pathlib.Path('src-tauri/src/migration.sql').read_text())
        for directory in ['preferences', 'activity', 'layout']:
            db.executescript((ROOT / directory / 'migration.sql').read_text())
        return db

    def write(self, db, revision=0, profile='default', workspace='personal', window='main', value=None):
        if value is None:
            value = json.dumps({'sidebarWidth': 230, 'inspectorWidth': 310, 'window': None, 'maximized': False})
        changed = db.execute(sql('write'), {'1': profile, '2': workspace, '3': window, '4': value, '5': revision}).rowcount
        db.commit()
        return changed

    def test_absent_and_create_read_update(self):
        db = self.connect()
        self.assertIsNone(db.execute(sql('read'), {'1': 'default', '2': 'personal', '3': 'main'}).fetchone())
        self.assertEqual(self.write(db), 1)
        self.assertEqual(self.write(db, 1), 1)
        row = db.execute(sql('read'), {'1': 'default', '2': 'personal', '3': 'main'}).fetchone()
        self.assertEqual(row[1], 2)
        self.assertEqual(json.loads(row[0])['sidebarWidth'], 230)

    def test_stale_create_update_and_missing_revision_do_not_overwrite(self):
        db = self.connect()
        self.assertEqual(self.write(db, 10), 0)
        self.assertEqual(self.write(db), 1)
        self.assertEqual(self.write(db), 0)
        self.assertEqual(self.write(db, 1), 1)
        self.assertEqual(self.write(db, 1), 0)

    def test_two_connections_cannot_write_the_same_revision(self):
        with tempfile.TemporaryDirectory(prefix='gitdesk-layout-') as directory:
            path = pathlib.Path(directory) / 'layout.sqlite3'
            first = self.connect(path)
            second = self.connect(path)
            self.assertEqual(self.write(first), 1)
            self.assertEqual(self.write(second), 0)
            self.assertEqual(self.write(second, 1), 1)
            self.assertEqual(self.write(first, 1), 0)

    def test_context_isolation(self):
        db = self.connect()
        self.assertEqual(self.write(db), 1)
        self.assertEqual(self.write(db, workspace='other'), 1)
        self.assertEqual(self.write(db, window='other'), 1)
        self.assertEqual(self.write(db, 1), 1)
        rows = db.execute('SELECT workspace_id,window_id,revision FROM layout_state ORDER BY workspace_id,window_id').fetchall()
        self.assertEqual(rows, [('other', 'main', 1), ('personal', 'main', 2), ('personal', 'other', 1)])

    def test_unknown_profile_and_invalid_json_are_rejected(self):
        for kwargs in [{'profile': 'missing'}, {'value': '{invalid'}]:
            db = self.connect()
            with self.assertRaises(sqlite3.IntegrityError):
                self.write(db, **kwargs)

    def test_repeated_migration_preserves_unknown_settings_and_layout(self):
        db = self.connect()
        db.execute("INSERT INTO settings(key,value) VALUES('future.layout','keep')")
        self.write(db)
        db.executescript(sql('migration'))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0], 4)
        self.assertEqual(db.execute('SELECT revision FROM layout_state').fetchone()[0], 1)
        self.assertEqual(db.execute('SELECT value FROM settings').fetchone()[0], 'keep')


if __name__ == '__main__':
    unittest.main()
