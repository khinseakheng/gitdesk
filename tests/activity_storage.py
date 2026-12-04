"""Real SQLite operation-journal migration, crash-state and recovery checks."""
import pathlib
import sqlite3
import tempfile
import unittest
ROOT=pathlib.Path('src-tauri/src/storage/activity')
def query(name):return (ROOT/(name+'.sql')).read_text()
class ActivityTests(unittest.TestCase):
    def connect(self,path=':memory:'):
        db=sqlite3.connect(path);self.addCleanup(db.close);db.executescript(pathlib.Path('src-tauri/src/migration.sql').read_text());db.executescript(pathlib.Path('src-tauri/src/storage/preferences/migration.sql').read_text());db.executescript(query('migration'));return db
    def start(self,db,id='clone-123-1'):
        db.execute(query('start'),{'1':id,'2':None,'3':'clone','4':'/private/destination','5':None});db.commit()
    def test_started_operation_survives_restart_and_requires_review(self):
        with tempfile.TemporaryDirectory(prefix='gitdesk-journal-')as directory:
            path=pathlib.Path(directory)/'state.sqlite3';db=self.connect(path);self.start(db);other=sqlite3.connect(path);self.addCleanup(other.close);other.execute(query('recover'));other.commit();row=other.execute(query('list'),{'1':None}).fetchone();self.assertEqual(row[4],'needs_review');self.assertEqual(row[-1],'AppInterrupted');self.assertNotIn('/private/destination',str(row));self.assertEqual(other.execute('SELECT destination FROM operation_journal').fetchone()[0],'/private/destination')
    def test_success_and_failure_remain_terminal_across_restart(self):
        db=self.connect();self.start(db);db.execute(query('finish'),{'1':'clone-123-1','2':'completed','3':'a'*64,'4':None,'5':'7'});db.commit();db.execute(query('recover'));row=db.execute(query('list'),{'1':'7'}).fetchone();self.assertEqual(row[4],'completed');self.assertEqual(row[6],'a'*64);self.assertEqual(row[1:3],('7','7'))
    def test_late_completion_cannot_overwrite_recovery_state(self):
        db=self.connect();self.start(db);db.execute(query('recover'));self.assertEqual(db.execute(query('finish'),{'1':'clone-123-1','2':'completed','3':None,'4':None,'5':None}).rowcount,0);self.assertEqual(db.execute(query('list'),{'1':None}).fetchone()[4],'needs_review')
    def test_review_is_explicit_and_does_not_delete_record_or_repo(self):
        db=self.connect();self.start(db);db.execute(query('recover'));db.execute(query('review'),{'1':'clone-123-1'});self.assertEqual(db.execute(query('list'),{'1':None}).fetchone()[4],'reviewed');self.assertEqual(db.execute('SELECT destination FROM operation_journal').fetchone()[0],'/private/destination')
    def test_schema_rejects_unknown_operation_states(self):
        db=self.connect();self.start(db)
        with self.assertRaises(sqlite3.IntegrityError):db.execute("UPDATE operation_journal SET state='pretend-success'")
    def test_schema_migration_keeps_registry_preferences_and_unknown_data(self):
        db=self.connect();db.execute("INSERT INTO repositories(path) VALUES('/tmp/keep')");db.execute("INSERT INTO settings(key,value) VALUES('future','keep')");db.commit();db.executescript(query('migration'));self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],3);self.assertEqual(db.execute('SELECT path FROM repositories').fetchone()[0],'/tmp/keep');self.assertEqual(db.execute('SELECT value FROM settings').fetchone()[0],'keep')
    def test_index_operation_migration_preserves_existing_journal_and_accepts_stage_kinds(self):
        db=self.connect();self.start(db)
        db.executescript(query('index-migration'))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],5)
        self.assertEqual(db.execute("SELECT destination FROM operation_journal WHERE id='clone-123-1'").fetchone()[0],'/private/destination')
        for kind in ('stage','unstage'):
            db.execute(query('start'),{'1':kind+'-123-2','2':'7','3':kind,'4':'/private/repo','5':None})
        db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT COUNT(*) FROM operation_journal WHERE state='needs_review'").fetchone()[0],3)
        with self.assertRaises(sqlite3.IntegrityError):
            db.execute(query('start'),{'1':'unknown-1','2':None,'3':'unknown','4':'/tmp','5':None})
    def test_index_migration_failure_rolls_back_existing_journal(self):
        db=self.connect();self.start(db)
        # A transaction keeps the table replacement and existing evidence atomic.
        db.execute('BEGIN')
        for statement in query('index-migration').split(';'):
            if statement.strip():db.execute(statement)
        db.rollback()
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],3)
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],1)
        with self.assertRaises(sqlite3.IntegrityError):
            db.execute(query('start'),{'1':'stage-1','2':None,'3':'stage','4':'/tmp','5':None})
    def test_commit_migration_preserves_stage_and_clone_history_and_recovers_commit(self):
        db=self.connect();self.start(db)
        db.executescript(query('index-migration'))
        db.execute(query('start'),{'1':'stage-123-2','2':'7','3':'stage','4':'/private/repo','5':None})
        db.commit();db.executescript(query('commit-migration'))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],6)
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],2)
        db.execute(query('start'),{'1':'commit-123-3','2':'7','3':'commit','4':'/private/repo','5':'a'*40})
        db.commit();db.execute(query('recover'))
        row=db.execute("SELECT kind,state,pre_head FROM operation_journal WHERE id='commit-123-3'").fetchone()
        self.assertEqual(row,('commit','needs_review','a'*40))
    def test_commit_migration_rolls_back_without_losing_history(self):
        db=self.connect();self.start(db);db.executescript(query('index-migration'));db.execute('BEGIN')
        for statement in query('commit-migration').split(';'):
            if statement.strip():db.execute(statement)
        db.rollback()
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],5)
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],1)
    def test_amend_migration_keeps_commit_records_and_recovers_interrupted_replacement(self):
        db=self.connect();self.start(db);db.executescript(query('index-migration'));db.executescript(query('commit-migration'))
        db.execute(query('start'),{'1':'commit-123-2','2':'7','3':'commit','4':'/private/repo','5':None});db.commit()
        db.executescript(query('amend-migration'))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],7)
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],2)
        db.execute(query('start'),{'1':'amend-123-3','2':'7','3':'amend','4':'/private/repo','5':'a'*40});db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT kind,state,pre_head FROM operation_journal WHERE id='amend-123-3'").fetchone(),('amend','needs_review','a'*40))
    def test_amend_migration_rollback_preserves_previous_schema_and_history(self):
        db=self.connect();self.start(db);db.executescript(query('index-migration'));db.executescript(query('commit-migration'));db.execute('BEGIN')
        for statement in query('amend-migration').split(';'):
            if statement.strip():db.execute(statement)
        db.rollback()
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],6)
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],1)
    def test_branch_migration_preserves_prior_entries_and_recovers_both_operations(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration'):db.executescript(query(name))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],8)
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],1)
        for kind in ('branch_create','branch_switch'):
            db.execute(query('start'),{'1':kind+'-123-2','2':'7','3':kind,'4':'/private/repo','5':'a'*40})
        db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT COUNT(*) FROM operation_journal WHERE kind LIKE 'branch_%' AND state='needs_review'").fetchone()[0],2)
    def test_branch_migration_rolls_back_without_losing_previous_records(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration'):db.executescript(query(name))
        db.execute('BEGIN')
        for statement in query('branch-migration').split(';'):
            if statement.strip():db.execute(statement)
        db.rollback()
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],7)
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],1)
    def test_hunk_migration_keeps_existing_records_and_recovers_hunk_actions(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration'):db.executescript(query(name))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],9)
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],1)
        for kind in ('stage_hunk','unstage_hunk'):
            db.execute(query('start'),{'1':kind+'-123-2','2':'7','3':kind,'4':'/private/repo','5':'a'*40})
        db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT COUNT(*) FROM operation_journal WHERE kind LIKE '%_hunk' AND state='needs_review'").fetchone()[0],2)
    def test_hunk_migration_rollback_preserves_previous_journal(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration'):db.executescript(query(name))
        db.execute('BEGIN')
        for statement in query('hunk-migration').split(';'):
            if statement.strip():db.execute(statement)
        db.rollback()
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],8)
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],1)
    def test_lines_migration_preserves_history_and_recovers_both_actions(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration','lines-migration'):db.executescript(query(name))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],10)
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],1)
        for kind in ('stage_lines','unstage_lines'):
            db.execute(query('start'),{'1':kind+'-123-2','2':'7','3':kind,'4':'/private/repo','5':'a'*40})
        db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT COUNT(*) FROM operation_journal WHERE kind LIKE '%_lines' AND state='needs_review'").fetchone()[0],2)
        with self.assertRaises(sqlite3.IntegrityError):
            db.execute(query('start'),{'1':'unknown-1','2':None,'3':'unknown','4':'/tmp','5':None})
    def test_lines_migration_rollback_keeps_prior_schema_and_evidence(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration'):db.executescript(query(name))
        db.execute('BEGIN')
        for statement in query('lines-migration').split(';'):
            if statement.strip():db.execute(statement)
        db.rollback()
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],9)
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],1)
        with self.assertRaises(sqlite3.IntegrityError):
            db.execute(query('start'),{'1':'stage-lines-1','2':None,'3':'stage_lines','4':'/tmp','5':None})
    def test_rename_migration_preserves_evidence_and_recovers_interrupted_rename(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration','lines-migration','rename-migration'):db.executescript(query(name))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],11)
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],1)
        db.execute(query('start'),{'1':'rename-1','2':'7','3':'branch_rename','4':'/private/repo','5':'a'*40})
        db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT state FROM operation_journal WHERE id='rename-1'").fetchone()[0],'needs_review')
    def test_rename_migration_rollback_retains_old_journal(self):
        db=self.connect();self.start(db);db.executescript(query('lines-migration'))
        db.execute('BEGIN')
        for statement in query('rename-migration').split(';'):
            if statement.strip():db.execute(statement)
        db.rollback()
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],10)
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],1)
    def test_delete_migration_preserves_evidence_and_recovers_interrupted_delete(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration','lines-migration','rename-migration','delete-migration'):db.executescript(query(name))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],12)
        db.execute(query('start'),{'1':'delete-1','2':'7','3':'branch_delete','4':'/private/repo','5':'a'*40})
        db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT state FROM operation_journal WHERE id='delete-1'").fetchone()[0],'needs_review')
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],2)
    def test_delete_migration_rollback_preserves_previous_journal(self):
        db=self.connect();self.start(db);db.executescript(query('rename-migration'));db.execute('BEGIN')
        for statement in query('delete-migration').split(';'):
            if statement.strip():db.execute(statement)
        db.rollback()
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],11)
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],1)
    def test_upstream_migration_preserves_evidence_and_recovers_interrupted_operation(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration','lines-migration','rename-migration','delete-migration','upstream-migration'):db.executescript(query(name))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],13)
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],1)
        db.execute(query('start'),{'1':'upstream-1','2':'7','3':'branch_upstream','4':'/private/repo','5':'a'*40})
        db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT state FROM operation_journal WHERE id='upstream-1'").fetchone()[0],'needs_review')
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],2)
    def test_upstream_migration_rollback_keeps_previous_schema_and_journal(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration','lines-migration','rename-migration','delete-migration'):db.executescript(query(name))
        db.execute('BEGIN')
        for statement in query('upstream-migration').split(';'):
            if statement.strip():db.execute(statement)
        db.rollback()
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],12)
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],1)
    def test_remote_migration_preserves_and_recovers_journal(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration','lines-migration','rename-migration','delete-migration','upstream-migration','remote-migration'):db.executescript(query(name))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],14)
        db.execute(query('start'),{'1':'remote-1','2':'7','3':'remote_config','4':'/private/repo','5':'a'*40})
        db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT state FROM operation_journal WHERE id='remote-1'").fetchone()[0],'needs_review')
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],2)
    def test_remote_migration_rolls_back(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration','lines-migration','rename-migration','delete-migration','upstream-migration'):db.executescript(query(name))
        db.execute('BEGIN')
        for statement in query('remote-migration').split(';'):
            if statement.strip():db.execute(statement)
        db.rollback()
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],13)
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],1)
    def test_prune_migration_preserves_and_recovers_journal(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration','lines-migration','rename-migration','delete-migration','upstream-migration','remote-migration','prune-migration'):db.executescript(query(name))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],15)
        db.execute(query('start'),{'1':'prune-1','2':'7','3':'remote_prune','4':'/private/repo','5':'a'*40})
        db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT state FROM operation_journal WHERE id='prune-1'").fetchone()[0],'needs_review')
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],2)
    def test_prune_migration_rolls_back(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration','lines-migration','rename-migration','delete-migration','upstream-migration','remote-migration'):db.executescript(query(name))
        db.execute('BEGIN')
        for statement in query('prune-migration').split(';'):
            if statement.strip():db.execute(statement)
        db.rollback()
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],14)
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],1)
    def test_fast_forward_migration_preserves_activity_and_recovers(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration','lines-migration','rename-migration','delete-migration','upstream-migration','remote-migration','prune-migration','fast-forward-migration'):db.executescript(query(name))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],16)
        db.execute(query('start'),{'1':'ff-1','2':'7','3':'fast_forward','4':'/private/repo','5':'a'*40})
        db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT state FROM operation_journal WHERE id='ff-1'").fetchone()[0],'needs_review')
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],2)
    def test_push_migration_preserves_history_and_recovers_uncertain_publication(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration','lines-migration','rename-migration','delete-migration','upstream-migration','remote-migration','prune-migration','fast-forward-migration','push-migration'):db.executescript(query(name))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],17)
        db.execute(query('start'),{'1':'push-1','2':'7','3':'push','4':'/private/repo','5':'a'*40})
        db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT state FROM operation_journal WHERE id='push-1'").fetchone()[0],'needs_review')
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],2)
    def test_remote_delete_migration_preserves_history_and_recovers_uncertain_publication(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration','lines-migration','rename-migration','delete-migration','upstream-migration','remote-migration','prune-migration','fast-forward-migration','push-migration','remote-delete-migration'):db.executescript(query(name))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],18)
        db.execute(query('start'),{'1':'delete-1','2':'7','3':'remote_branch_delete','4':'/private/repo','5':'a'*40})
        db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT state FROM operation_journal WHERE id='delete-1'").fetchone()[0],'needs_review')
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],2)
    def test_tag_push_migration_preserves_history_and_recovers_uncertain_publication(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration','lines-migration','rename-migration','delete-migration','upstream-migration','remote-migration','prune-migration','fast-forward-migration','push-migration','remote-delete-migration','tag-push-migration'):db.executescript(query(name))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],19)
        db.execute(query('start'),{'1':'tag-1','2':'7','3':'tag_push','4':'/private/repo','5':'a'*40})
        db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT state FROM operation_journal WHERE id='tag-1'").fetchone()[0],'needs_review')
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],2)
    def test_tag_create_migration_preserves_history_and_recovers_uncertain_publication(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration','lines-migration','rename-migration','delete-migration','upstream-migration','remote-migration','prune-migration','fast-forward-migration','push-migration','remote-delete-migration','tag-push-migration','tag-create-migration'):db.executescript(query(name))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],20)
        db.execute(query('start'),{'1':'tag-create-1','2':'7','3':'tag_create','4':'/private/repo','5':'a'*40})
        db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT state FROM operation_journal WHERE id='tag-create-1'").fetchone()[0],'needs_review')
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],2)
    def test_tag_delete_migration_preserves_history_and_recovers_uncertain_publication(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration','lines-migration','rename-migration','delete-migration','upstream-migration','remote-migration','prune-migration','fast-forward-migration','push-migration','remote-delete-migration','tag-push-migration','tag-create-migration','tag-delete-migration'):db.executescript(query(name))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],21)
        db.execute(query('start'),{'1':'tag-delete-1','2':'7','3':'tag_delete','4':'/private/repo','5':'a'*40})
        db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT state FROM operation_journal WHERE id='tag-delete-1'").fetchone()[0],'needs_review')
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],2)
    def test_remote_tag_delete_migration_preserves_history_and_recovers_uncertain_publication(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration','lines-migration','rename-migration','delete-migration','upstream-migration','remote-migration','prune-migration','fast-forward-migration','push-migration','remote-delete-migration','tag-push-migration','tag-create-migration','tag-delete-migration','remote-tag-delete-migration'):db.executescript(query(name))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],22)
        db.execute(query('start'),{'1':'remote-tag-delete-1','2':'7','3':'remote_tag_delete','4':'/private/repo','5':'a'*40})
        db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT state FROM operation_journal WHERE id='remote-tag-delete-1'").fetchone()[0],'needs_review')
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],2)
    def test_tag_annotate_migration_preserves_history_and_recovers_uncertain_publication(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration','lines-migration','rename-migration','delete-migration','upstream-migration','remote-migration','prune-migration','fast-forward-migration','push-migration','remote-delete-migration','tag-push-migration','tag-create-migration','tag-delete-migration','remote-tag-delete-migration','tag-annotate-migration'):db.executescript(query(name))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],23)
        db.execute(query('start'),{'1':'tag-annotate-1','2':'7','3':'tag_annotate','4':'/private/repo','5':'a'*40})
        db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT state FROM operation_journal WHERE id='tag-annotate-1'").fetchone()[0],'needs_review')
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],2)
    def test_tag_move_migration_preserves_history_and_recovers_uncertain_publication(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration','lines-migration','rename-migration','delete-migration','upstream-migration','remote-migration','prune-migration','fast-forward-migration','push-migration','remote-delete-migration','tag-push-migration','tag-create-migration','tag-delete-migration','remote-tag-delete-migration','tag-annotate-migration','tag-move-migration'):db.executescript(query(name))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],24)
        db.execute(query('start'),{'1':'tag-move-1','2':'7','3':'tag_move','4':'/private/repo','5':'a'*40})
        db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT state FROM operation_journal WHERE id='tag-move-1'").fetchone()[0],'needs_review')
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],2)
    def test_conflict_reopen_migration_preserves_history_and_recovers_uncertain_publication(self):
        db=self.connect();self.start(db)
        for name in ('index-migration','commit-migration','amend-migration','branch-migration','hunk-migration','lines-migration','rename-migration','delete-migration','upstream-migration','remote-migration','prune-migration','fast-forward-migration','push-migration','remote-delete-migration','tag-push-migration','tag-create-migration','tag-delete-migration','remote-tag-delete-migration','tag-annotate-migration','tag-move-migration','conflict-reopen-migration'):db.executescript(query(name))
        self.assertEqual(db.execute('PRAGMA user_version').fetchone()[0],25)
        db.execute(query('start'),{'1':'conflict-reopen-1','2':'7','3':'conflict_reopen','4':'/private/repo','5':'a'*40})
        db.commit();db.execute(query('recover'))
        self.assertEqual(db.execute("SELECT state FROM operation_journal WHERE id='conflict-reopen-1'").fetchone()[0],'needs_review')
        self.assertEqual(db.execute('SELECT COUNT(*) FROM operation_journal').fetchone()[0],2)
if __name__=='__main__':unittest.main()
