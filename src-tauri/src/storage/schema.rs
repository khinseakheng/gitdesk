//! Startup migrations and the matching maximum supported schema version.
use rusqlite::Connection;
const CURRENT_VERSION: i64 = 25;
pub fn migrate(db: &Connection) -> Result<(), Box<dyn std::error::Error>> {
    let schema_version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if schema_version > CURRENT_VERSION {
        return Err("This settings database was created by a newer GitDesk version.".into());
    }
    if schema_version == 0 {
        db.execute_batch(include_str!("../migration.sql"))?;
    }
    let transaction = db.unchecked_transaction()?;
    transaction.execute_batch(include_str!("preferences/migration.sql"))?;
    transaction.execute_batch(include_str!("activity/migration.sql"))?;
    transaction.execute(include_str!("activity/recover.sql"), [])?;
    transaction.execute_batch(include_str!("layout/migration.sql"))?;
    if schema_version < 5 {
        transaction.execute_batch(include_str!("activity/index-migration.sql"))?;
    } else {
        transaction.pragma_update(None, "user_version", 5)?;
    }
    if schema_version < 6 {
        transaction.execute_batch(include_str!("activity/commit-migration.sql"))?;
    } else {
        transaction.pragma_update(None, "user_version", 6)?;
    }
    if schema_version < 7 {
        transaction.execute_batch(include_str!("activity/amend-migration.sql"))?;
    } else {
        transaction.pragma_update(None, "user_version", 7)?;
    }
    if schema_version < 8 {
        transaction.execute_batch(include_str!("activity/branch-migration.sql"))?;
    } else {
        transaction.pragma_update(None, "user_version", 8)?;
    }
    if schema_version < 9 {
        transaction.execute_batch(include_str!("activity/hunk-migration.sql"))?;
    } else {
        transaction.pragma_update(None, "user_version", 9)?;
    }
    if schema_version < 10 {
        transaction.execute_batch(include_str!("activity/lines-migration.sql"))?;
    } else {
        transaction.pragma_update(None, "user_version", 10)?;
    }
    if schema_version < 11 {
        transaction.execute_batch(include_str!("activity/rename-migration.sql"))?;
    } else {
        transaction.pragma_update(None, "user_version", 11)?;
    }
    if schema_version < 12 {
        transaction.execute_batch(include_str!("activity/delete-migration.sql"))?;
    } else {
        transaction.pragma_update(None, "user_version", 12)?;
    }
    if schema_version < 13 {
        transaction.execute_batch(include_str!("activity/upstream-migration.sql"))?;
    }
    if schema_version < 14 {
        transaction.execute_batch(include_str!("activity/remote-migration.sql"))?;
    } else {
        transaction.pragma_update(None, "user_version", CURRENT_VERSION)?;
    }
    if schema_version < 15 {
        transaction.execute_batch(include_str!("activity/prune-migration.sql"))?;
    }
    transaction.pragma_update(None, "user_version", CURRENT_VERSION)?;
    if schema_version < 16 {
        transaction.execute_batch(include_str!("activity/fast-forward-migration.sql"))?;
    }
    transaction.pragma_update(None, "user_version", CURRENT_VERSION)?;
    if schema_version < 17 {
        transaction.execute_batch(include_str!("activity/push-migration.sql"))?;
    }
    transaction.pragma_update(None, "user_version", CURRENT_VERSION)?;
    if schema_version < 18 {
        transaction.execute_batch(include_str!("activity/remote-delete-migration.sql"))?;
    }
    transaction.pragma_update(None, "user_version", CURRENT_VERSION)?;
    if schema_version < 19 {
        transaction.execute_batch(include_str!("activity/tag-push-migration.sql"))?;
    }
    transaction.pragma_update(None, "user_version", CURRENT_VERSION)?;
    if schema_version < 20 {
        transaction.execute_batch(include_str!("activity/tag-create-migration.sql"))?;
    }
    transaction.pragma_update(None, "user_version", CURRENT_VERSION)?;
    if schema_version < 21 {
        transaction.execute_batch(include_str!("activity/tag-delete-migration.sql"))?;
    }
    transaction.pragma_update(None, "user_version", CURRENT_VERSION)?;
    if schema_version < 22 {
        transaction.execute_batch(include_str!("activity/remote-tag-delete-migration.sql"))?;
    }
    transaction.pragma_update(None, "user_version", CURRENT_VERSION)?;
    if schema_version < 23 {
        transaction.execute_batch(include_str!("activity/tag-annotate-migration.sql"))?;
    }
    transaction.pragma_update(None, "user_version", CURRENT_VERSION)?;
    if schema_version < 24 {
        transaction.execute_batch(include_str!("activity/tag-move-migration.sql"))?;
    }
    if schema_version < 25 {
        transaction.execute_batch(include_str!("activity/conflict-reopen-migration.sql"))?;
    }
    transaction.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn current_database_reopens_with_saved_settings_and_activity() {
        let db = Connection::open_in_memory().unwrap();
        migrate(&db).unwrap();
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            CURRENT_VERSION
        );
        db.execute(
            "INSERT INTO settings(key,value) VALUES ('regression.saved','keep')",
            [],
        )
        .unwrap();
        db.execute("INSERT INTO operation_journal(id,kind,state,destination) VALUES ('regression.remote','remote_config','completed','fixture')", []).unwrap();
        db.execute("INSERT INTO operation_journal(id,kind,state,destination) VALUES ('regression.remote-tag','remote_tag_delete','running','fixture')", []).unwrap();
        db.execute("INSERT INTO operation_journal(id,kind,state,destination) VALUES ('regression.tag-annotation','tag_annotate','running','fixture')", []).unwrap();
        db.execute("INSERT INTO operation_journal(id,kind,state,destination) VALUES ('regression.tag-move','tag_move','running','fixture')", []).unwrap();
        db.execute("INSERT INTO operation_journal(id,kind,state,destination) VALUES ('regression.conflict-reopen','conflict_reopen','running','fixture')", []).unwrap();
        migrate(&db).unwrap();
        assert_eq!(
            db.query_row(
                "SELECT state FROM operation_journal WHERE id='regression.conflict-reopen'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            "needs_review"
        );
        assert_eq!(
            db.query_row(
                "SELECT state FROM operation_journal WHERE id='regression.tag-move'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            "needs_review"
        );
        assert_eq!(
            db.query_row(
                "SELECT state FROM operation_journal WHERE id='regression.tag-annotation'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            "needs_review"
        );
        assert_eq!(
            db.query_row(
                "SELECT state FROM operation_journal WHERE id='regression.remote-tag'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            "needs_review"
        );
        assert_eq!(
            db.query_row(
                "SELECT value FROM settings WHERE key='regression.saved'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            "keep"
        );
        assert_eq!(
            db.query_row(
                "SELECT kind FROM operation_journal WHERE id='regression.remote'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            "remote_config"
        );
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            CURRENT_VERSION
        );
    }
    #[test]
    fn future_database_is_rejected_without_modifying_it() {
        let db = Connection::open_in_memory().unwrap();
        db.pragma_update(None, "user_version", CURRENT_VERSION + 1)
            .unwrap();
        assert!(migrate(&db)
            .unwrap_err()
            .to_string()
            .contains("newer GitDesk"));
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            CURRENT_VERSION + 1
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM sqlite_master", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}
