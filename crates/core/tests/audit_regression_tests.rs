//! Regression tests for the 2026-12-24 audit findings.
//! Clipboard-touching paths (FILE CF_HDROP copy, secret auto-clear) are
//! verified manually on Windows; everything here runs headless.

use smartclipboard_core::database::Database;
use smartclipboard_core::import_export::export_to_json;

fn temp_db(name: &str) -> (tempfile::TempDir, Database) {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Database::open_read_write(dir.path().join(name)).expect("open");
    (dir, db)
}

#[test]
fn lowered_max_history_applies_without_new_capture() {
    let (_dir, db) = temp_db("cap.db");
    db.set_setting("max_history", "100000").expect("raise cap");
    for i in 0..5 {
        db.add_item(&format!("cap item {}", i), None, "TEXT")
            .expect("add");
    }
    assert_eq!(db.list_history(1000).expect("list").len(), 5);
    // ISSUE-010: the lowered cap must apply at once.
    db.set_setting("max_history", "2").expect("lower cap");
    assert_eq!(db.list_history(1000).expect("list").len(), 2);
}

#[test]
fn json_export_covers_every_row() {
    let (_dir, db) = temp_db("export.db");
    db.set_setting("max_history", "1000000").expect("raise cap");
    db.with_conn(|conn| {
        for i in 0..10_500 {
            conn.execute(
                "INSERT INTO history (content, type, timestamp) VALUES (?, 'TEXT', '2026-01-01 00:00:00')",
                rusqlite::params![format!("bulk {}", i)],
            )?;
        }
        Ok::<(), smartclipboard_core::errors::AppError>(())
    })
    .expect("bulk insert");
    // ISSUE-011: the old 10,000-row cap silently truncated the export.
    let json = export_to_json(&db).expect("export");
    let value: serde_json::Value = serde_json::from_str(&json).expect("parse");
    assert_eq!(value["item_count"], 10_500);
    assert_eq!(value["history"].as_array().expect("array").len(), 10_500);
}
