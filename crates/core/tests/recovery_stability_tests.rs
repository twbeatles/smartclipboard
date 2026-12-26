use std::fs;
use std::path::PathBuf;
use tempfile::NamedTempFile;

use rusqlite::Connection;
use smartclipboard_core::database::Database;

fn create_temp_db_copy() -> (NamedTempFile, Database) {
    let fixture_path = PathBuf::from("fixtures/synthetic_test_v6.db");
    assert!(fixture_path.exists());

    let temp = NamedTempFile::new().expect("create temp file");
    fs::copy(&fixture_path, temp.path()).expect("copy fixture db");

    let db = Database::open_read_write(temp.path()).expect("open read write");
    (temp, db)
}

#[test]
fn test_restore_clears_missing_collection() {
    let (_temp, db) = create_temp_db_copy();
    let col_id = db
        .add_collection("Doomed", "📁", "#6366f1")
        .expect("add col");
    let (item_id, _) = db
        .add_item("restore probe", None, "TEXT")
        .expect("add item");
    db.with_conn(|conn| {
        conn.execute(
            "UPDATE history SET collection_id = ? WHERE id = ?",
            rusqlite::params![col_id, item_id],
        )?;
        Ok(())
    })
    .expect("assign collection");

    db.soft_delete(item_id).expect("soft delete");
    let trash: Vec<i64> = db
        .with_conn(|conn| {
            let mut stmt = conn.prepare("SELECT id FROM deleted_history WHERE original_id = ?")?;
            let rows = stmt.query_map(rusqlite::params![item_id], |r| r.get(0))?;
            let mut ids = Vec::new();
            for r in rows {
                ids.push(r?);
            }
            Ok(ids)
        })
        .expect("trash ids");
    assert_eq!(trash.len(), 1);

    db.delete_collection(col_id).expect("delete collection");
    let new_id = db.restore_item(trash[0]).expect("restore");
    let detail = db.get_history_detail(new_id).expect("detail");
    assert_eq!(
        detail.collection_id, None,
        "dangling collection must become NULL"
    );
}

#[test]
fn test_file_trash_roundtrip_preserves_signature() {
    let (_temp, db) = create_temp_db_copy();
    let files = "C:\\roundtrip\\one.txt\nC:\\roundtrip\\two.txt";
    let (item_id, _) = db.add_item(files, None, "FILE").expect("add file");
    let before_sig = db
        .get_history_detail(item_id)
        .expect("detail")
        .file_signature;
    assert!(!before_sig.is_empty());

    db.soft_delete(item_id).expect("soft delete");
    let trash_id: i64 = db
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT id FROM deleted_history WHERE original_id = ?",
                rusqlite::params![item_id],
                |r| r.get(0),
            )?)
        })
        .expect("trash id");
    let restored = db.restore_item(trash_id).expect("restore");
    let after = db.get_history_detail(restored).expect("detail");
    assert_eq!(after.file_signature, before_sig);

    let (_, updated) = db.add_item(files, None, "FILE").expect("re-add");
    assert!(updated, "restored FILE must match signature dedupe");
}

#[test]
fn test_purge_expired_trash() {
    let (_temp, db) = create_temp_db_copy();
    // The shared fixture ships an already-expired trash row; clear it so the
    // test observes only rows it creates itself.
    db.with_conn(|conn| {
        conn.execute("DELETE FROM deleted_history", [])?;
        Ok(())
    })
    .expect("clear trash");
    let (item_id, _) = db.add_item("purge probe", None, "TEXT").expect("add");
    db.soft_delete(item_id).expect("soft delete");
    db.with_conn(|conn| {
        conn.execute(
            "UPDATE deleted_history SET expires_at = '2000-01-01 00:00:00' WHERE original_id = ?",
            rusqlite::params![item_id],
        )?;
        Ok(())
    })
    .expect("expire row");

    let (fresh_id, _) = db.add_item("fresh probe", None, "TEXT").expect("add fresh");
    db.soft_delete(fresh_id).expect("soft delete fresh");

    let purged = db.purge_expired_trash().expect("purge");
    assert_eq!(purged, 1);
    assert_eq!(db.get_trash().expect("trash").len(), 1);
}

#[test]
fn test_purge_backfills_missing_expiry_from_deletion_time() {
    let (_temp, db) = create_temp_db_copy();
    db.with_conn(|conn| {
        conn.execute("DELETE FROM deleted_history", [])?;
        Ok(())
    })
    .expect("clear trash");
    // A legacy row with no expiry but an old deletion time must expire.
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO deleted_history (original_id, content, type, deleted_at, expires_at) \
             VALUES (1, 'old', 'TEXT', '2000-01-02 00:00:00', NULL)",
            [],
        )?;
        // A recent deletion without expiry must be kept with a backfilled date.
        conn.execute(
            "INSERT INTO deleted_history (original_id, content, type, deleted_at, expires_at) \
             VALUES (2, 'new', 'TEXT', datetime('now', 'localtime'), '')",
            [],
        )?;
        Ok(())
    })
    .expect("seed legacy rows");

    let purged = db.purge_expired_trash().expect("purge");
    assert_eq!(purged, 1, "only the old legacy row must expire");
    let trash = db.get_trash().expect("trash");
    assert_eq!(trash.len(), 1);
    let kept_expiry: String = db
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT expires_at FROM deleted_history WHERE original_id = 2",
                [],
                |r| r.get(0),
            )?)
        })
        .expect("kept expiry");
    assert!(
        !kept_expiry.is_empty(),
        "the kept row must carry a backfilled expiry"
    );
}

#[test]
fn test_enforce_history_limit_keeps_pinned() {
    let (_temp, db) = create_temp_db_copy();
    db.set_setting("max_history", "3").expect("set limit");
    db.with_conn(|conn| {
        conn.execute("DELETE FROM history", [])?;
        Ok(())
    })
    .expect("clear");

    let (pinned_id, _) = db
        .add_item("pinned survivor", None, "TEXT")
        .expect("add pinned");
    assert!(db.toggle_pin(pinned_id).expect("pin"));
    for i in 0..5 {
        db.add_item(&format!("ephemeral {}", i), None, "TEXT")
            .expect("add");
    }

    let deleted = db.enforce_history_limit().expect("enforce");
    assert!(deleted >= 2);
    let items = db.list_history(100).expect("list");
    assert!(
        items.iter().any(|i| i.id == pinned_id),
        "pinned row must survive"
    );
    assert_eq!(items.iter().filter(|i| !i.pinned).count(), 3);
}

#[test]
fn test_latest_paste_candidate_ignores_pin_order() {
    let (_temp, db) = create_temp_db_copy();
    db.with_conn(|conn| {
        conn.execute("DELETE FROM history", [])?;
        Ok(())
    })
    .expect("clear");

    let (old_id, _) = db.add_item("older pinned", None, "TEXT").expect("add old");
    assert!(db.toggle_pin(old_id).expect("pin"));
    db.add_item("newer plain", None, "TEXT").expect("add new");

    let candidate = db
        .latest_paste_candidate()
        .expect("candidate")
        .expect("some");
    assert_eq!(candidate.content, "newer plain");
}

#[test]
fn test_migrate_adds_missing_columns() {
    let temp = NamedTempFile::new().expect("temp file");
    {
        let db = Database::open_read_write(temp.path()).expect("open");
        db.with_conn(|conn| {
            conn.execute("DROP TABLE IF EXISTS history", [])?;
            conn.execute(
                "CREATE TABLE history (id INTEGER PRIMARY KEY AUTOINCREMENT, content TEXT)",
                [],
            )?;
            Ok(())
        })
        .expect("shrink history");
    }

    let db = Database::open_read_write(temp.path()).expect("reopen");
    let cols: Vec<String> = db
        .with_conn(|conn| {
            let mut stmt = conn.prepare("PRAGMA table_info(history)")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r?);
            }
            Ok(out)
        })
        .expect("columns");
    for required in [
        "url_title",
        "file_signature",
        "file_path",
        "tags",
        "collection_id",
    ] {
        assert!(
            cols.contains(&required.to_string()),
            "missing migrated column {}",
            required
        );
    }
    db.add_item("post-migration write", None, "TEXT")
        .expect("write after migrate");
}

#[test]
fn test_snippet_shortcut_collision() {
    let (_temp, db) = create_temp_db_copy();
    db.with_conn(|conn| {
        conn.execute("DELETE FROM snippets", [])?;
        Ok(())
    })
    .expect("clear");

    db.add_snippet("a", "content a", Some("Ctrl+1"), "일반")
        .expect("add a");
    assert!(db
        .add_snippet("b", "content b", Some("Ctrl+1"), "일반")
        .is_err());
    let b_id = db
        .add_snippet("b", "content b", Some("Ctrl+2"), "일반")
        .expect("add b");
    assert!(db
        .update_snippet(b_id, "b", "content b", Some("Ctrl+1"), "일반")
        .is_err());
    db.update_snippet(b_id, "b", "content b", Some("Ctrl+2"), "일반")
        .expect("same shortcut ok");
    db.update_snippet(b_id, "b", "content b", None, "일반")
        .expect("clear shortcut ok");
}

fn create_fresh_db(name: &str) -> (tempfile::TempDir, Database) {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Database::open_read_write(dir.path().join(name)).expect("open fresh");
    (dir, db)
}

#[test]
fn test_fresh_db_rejects_duplicate_snippet_shortcut_on_update() {
    let (_dir, db) = create_fresh_db("fresh_snippet_dup.db");
    db.add_snippet("a", "content a", Some("Ctrl+1"), "일반")
        .expect("add a");
    let b_id = db
        .add_snippet("b", "content b", Some("Ctrl+2"), "일반")
        .expect("add b");
    assert!(
        db.update_snippet(b_id, "b", "content b", Some("Ctrl+1"), "일반")
            .is_err(),
        "updating onto another snippet's shortcut must fail on a fresh DB"
    );
    db.update_snippet(b_id, "b", "content b", Some("Ctrl+2"), "일반")
        .expect("keeping the same shortcut must succeed");
    db.update_snippet(b_id, "b", "content b", None, "일반")
        .expect("clearing the shortcut must succeed");
}

#[test]
fn test_fresh_db_rejects_duplicate_collection_name() {
    let (_dir, db) = create_fresh_db("fresh_collection_dup.db");
    db.add_collection("Work", "📁", "#6366f1").expect("add");
    assert!(
        db.add_collection("Work", "📁", "#6366f1").is_err(),
        "duplicate collection name must fail on a fresh DB"
    );
    let other = db
        .add_collection("Private", "📁", "#6366f1")
        .expect("add other");
    assert!(
        db.update_collection(other, "Work", "📁", "#6366f1")
            .is_err(),
        "renaming onto another collection's name must fail on a fresh DB"
    );
    db.update_collection(other, "Private", "📁", "#6366f1")
        .expect("keeping the same name must succeed");
}

#[test]
fn test_migrated_db_without_collection_constraint_rejects_duplicates() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("legacy_no_unique.db");
    {
        let conn = Connection::open(&path).expect("seed legacy db");
        conn.execute_batch(
            "CREATE TABLE collections (id INTEGER PRIMARY KEY AUTOINCREMENT, \
             name TEXT NOT NULL, icon TEXT, color TEXT, created_at TEXT); \
             INSERT INTO collections (name, icon, color) VALUES ('Work', 'x', 'y');",
        )
        .expect("seed");
    }
    let db = Database::open_read_write(&path).expect("migrated DB must keep opening");
    assert!(
        db.add_collection("Work", "📁", "#6366f1").is_err(),
        "duplicate collection name must fail even when the old table lacks UNIQUE"
    );
    db.add_collection("Private", "📁", "#6366f1")
        .expect("a new name must still work");
}

#[test]
fn test_fresh_db_has_legacy_parity_indexes() {
    let (_dir, db) = create_fresh_db("fresh_indexes.db");
    let names: Vec<String> = db
        .with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name IN ('snippets', 'collections', 'history')",
            )?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r?);
            }
            Ok(out)
        })
        .expect("index names");
    for required in [
        "idx_snippets_shortcut_unique",
        "idx_collections_name_unique",
        "idx_history_timestamp",
        "idx_history_type",
        "idx_history_bookmark",
        "idx_history_pinned",
        "idx_history_file_signature",
    ] {
        assert!(
            names.contains(&required.to_string()),
            "fresh DB must carry {} like the legacy edition",
            required
        );
    }
    // Collections carry their uniqueness as a table constraint (autoindex),
    // which enforces the same policy without a legacy-named index.
    let collections_unique: bool = db
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master \
                 WHERE tbl_name = 'collections' AND sql LIKE '%UNIQUE%')",
                [],
                |r| r.get(0),
            )?)
        })
        .expect("collections unique check");
    assert!(
        collections_unique,
        "fresh DB must keep collections.name unique like the legacy edition"
    );
}

#[test]
fn test_fts_failure_falls_back_to_like() {
    let (_temp, db) = create_temp_db_copy();
    db.add_item("fallback-probe-xyz-unique", None, "TEXT")
        .expect("add probe");
    db.with_conn(|conn| {
        conn.execute("DROP TABLE history_fts", [])?;
        Ok(())
    })
    .expect("break fts");

    let filter = smartclipboard_core::database::SearchFilter {
        query: "fallback-probe-xyz-unique".to_string(),
        ..Default::default()
    };
    let results = db.search_items(&filter).expect("search must not fail");
    assert!(results
        .iter()
        .any(|i| i.content.contains("fallback-probe-xyz-unique")));
}

/// Trash and transform writes must wait for another connection's lock instead
/// of failing at once.
#[test]
fn test_multi_step_writes_wait_for_a_lock() {
    let (temp, db) = create_temp_db_copy();
    let (item_id, _) = db.add_item("lock probe", None, "TEXT").expect("add item");
    let while_locked = |work: &dyn Fn()| {
        let other = rusqlite::Connection::open(temp.path()).expect("second connection");
        other.execute_batch("BEGIN IMMEDIATE").expect("lock");
        let unlock = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            other.execute_batch("ROLLBACK").expect("unlock");
        });
        work();
        unlock.join().expect("unlock thread");
    };

    while_locked(&|| {
        db.replace_text_item_or_merge(item_id, "lock probe 2", "TEXT")
            .expect("replace waits");
    });
    while_locked(&|| db.soft_delete(item_id).expect("delete waits"));
    let trash_id: i64 = db
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT id FROM deleted_history WHERE original_id = ?",
                [item_id],
                |r| r.get(0),
            )?)
        })
        .expect("trash id");
    while_locked(&|| {
        db.restore_item(trash_id).expect("restore waits");
    });
}

/// A restore that cannot finish must not leave the item in both places.
#[test]
fn test_failed_restore_rolls_back() {
    let (_temp, db) = create_temp_db_copy();
    let (item_id, _) = db
        .add_item("rollback probe", None, "TEXT")
        .expect("add item");
    db.soft_delete(item_id).expect("soft delete");
    let count = |table: &str| -> i64 {
        db.with_conn(|conn| {
            let sql = format!("SELECT COUNT(*) FROM {table} WHERE content = 'rollback probe'");
            Ok(conn.query_row(&sql, [], |r| r.get(0))?)
        })
        .expect("count")
    };
    let trash_id: i64 = db
        .with_conn(|conn| {
            conn.execute_batch(
                "CREATE TRIGGER block_delete BEFORE DELETE ON deleted_history \
                 BEGIN SELECT RAISE(ABORT, 'blocked'); END",
            )?;
            Ok(conn.query_row(
                "SELECT id FROM deleted_history WHERE content = 'rollback probe'",
                [],
                |r| r.get(0),
            )?)
        })
        .expect("trash id");

    assert!(db.restore_item(trash_id).is_err());
    assert_eq!((count("history"), count("deleted_history")), (0, 1));
}
