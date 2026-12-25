//! Regression tests for the 2026-12-24 audit findings.
//! Clipboard-touching paths (FILE CF_HDROP copy, secret auto-clear) are
//! verified manually on Windows; everything here runs headless.

use smartclipboard_core::database::models::SearchFilter;
use smartclipboard_core::database::Database;
use smartclipboard_core::import_export::{export_to_json, import_from_json};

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

fn search_all(query: &str) -> SearchFilter {
    SearchFilter {
        query: query.to_string(),
        type_filter: None,
        tag_filter: None,
        bookmarked: None,
        pinned: None,
        collection_id: None,
        limit: Some(100),
    }
}

#[test]
fn like_fallback_treats_wildcards_as_literal_text() {
    let (_dir, db) = temp_db("like.db");
    db.set_setting("max_history", "1000000").expect("raise cap");
    db.add_item("100% legit", None, "TEXT").expect("add");
    db.add_item("1000 items", None, "TEXT").expect("add");
    // "%" alone yields no FTS expression, so the LIKE fallback runs.
    let hits = db.search_items(&search_all("%")).expect("search");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].content, "100% legit");
}

#[test]
fn import_rejects_garbage_timestamps_and_keeps_iso_instants() {
    let (_dir, db) = temp_db("ts.db");
    let payload = serde_json::json!({
        "items": [
            {"content": "garbage time", "type": "TEXT", "timestamp": "yesterday-ish"},
            {"content": "iso time", "type": "TEXT", "timestamp": "2026-03-04T05:06:07+09:00"},
            {"content": "native time", "type": "TEXT", "timestamp": "2026-03-04 05:06:07"},
            {"content": "date only", "type": "TEXT", "timestamp": "2026-03-04"},
        ]
    });
    import_from_json(&payload.to_string(), &db).expect("import");
    let rows = db.list_history(100).expect("list");
    assert_eq!(rows.len(), 4);
    for row in &rows {
        // Every stored timestamp must keep lexical ordering intact.
        assert!(
            chrono::NaiveDateTime::parse_from_str(&row.timestamp, "%Y-%m-%d %H:%M:%S").is_ok(),
            "bad timestamp stored: {}",
            row.timestamp
        );
    }
    let by_content: std::collections::HashMap<_, _> = rows
        .iter()
        .map(|r| (r.content.as_str(), r.timestamp.as_str()))
        .collect();
    assert_eq!(by_content["native time"], "2026-03-04 05:06:07");
    assert_eq!(by_content["date only"], "2026-03-04 00:00:00");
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
