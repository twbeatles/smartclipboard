use std::fs;
use std::path::PathBuf;
use tempfile::NamedTempFile;

use smartclipboard_core::database::{Database, SearchFilter};

fn create_temp_db_copy() -> (NamedTempFile, Database) {
    let fixture_path = PathBuf::from("fixtures/synthetic_test_v6.db");
    assert!(fixture_path.exists());

    let temp = NamedTempFile::new().expect("create temp file");
    fs::copy(&fixture_path, temp.path()).expect("copy fixture db");

    let db = Database::open_read_write(temp.path()).expect("open read write");
    (temp, db)
}

#[test]
fn test_soft_delete_all_moves_only_unpinned_to_trash() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Database::open_read_write(dir.path().join("fresh_clear.db")).expect("open");

    for i in 0..3 {
        db.add_item(&format!("clear probe {}", i), None, "TEXT")
            .expect("add");
    }
    let (pinned_id, _) = db.add_item("keep me", None, "TEXT").expect("pinned");
    assert!(db.toggle_pin(pinned_id).expect("pin"));

    let moved = db.soft_delete_all().expect("clear");
    assert_eq!(moved, 3);

    let remaining = db.list_history(1000).expect("list");
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, pinned_id);

    let trash = db.get_trash().expect("trash");
    assert_eq!(trash.len(), 3);
}

#[test]
fn test_latest_paste_candidate_includes_images_newest_first() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Database::open_read_write(dir.path().join("fresh_paste.db")).expect("open");

    db.add_item("older text", None, "TEXT").expect("text");
    let (image_id, _) = db
        .add_item("이미지 [2x2]", Some(&[9u8]), "IMAGE")
        .expect("image");
    let latest = db
        .latest_paste_candidate()
        .expect("candidate")
        .expect("some");
    assert_eq!(latest.id, image_id, "images are pasteable too");
    assert_eq!(latest.r#type, "IMAGE");

    db.add_item("newer text", None, "TEXT").expect("text 2");
    let latest = db
        .latest_paste_candidate()
        .expect("candidate")
        .expect("some");
    assert_eq!(latest.content, "newer text", "strictly newest-copy-first");
}

#[test]
fn test_image_limit_keeps_newest_and_pinned() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Database::open_read_write(dir.path().join("fresh_images.db")).expect("open");

    // Oldest image stays because it is pinned.
    let (pinned_id, _) = db
        .add_item("고정 이미지", Some(&[1u8]), "IMAGE")
        .expect("pinned image");
    assert!(db.toggle_pin(pinned_id).expect("pin"));

    for i in 0..25 {
        db.add_item(&format!("이미지 [{}x{}]", i, i), Some(&[i as u8]), "IMAGE")
            .expect("image");
    }

    let removed = db.enforce_image_limit().expect("enforce");
    assert_eq!(removed, 5, "25 unpinned images must shrink to the 20 cap");

    let images = db
        .list_history(1000)
        .expect("list")
        .into_iter()
        .filter(|i| i.r#type == "IMAGE")
        .collect::<Vec<_>>();
    assert_eq!(images.len(), 21, "20 newest plus the pinned one");
    assert!(images.iter().any(|i| i.id == pinned_id));
    assert!(
        !images.iter().any(|i| i.content == "이미지 [0x0]"),
        "oldest unpinned image must be pruned first"
    );
}

#[test]
fn test_lowered_max_images_applies_without_new_capture() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Database::open_read_write(dir.path().join("fresh_images_setting.db")).expect("open");

    for i in 0..8 {
        db.add_item(&format!("이미지 [{}x{}]", i, i), Some(&[i as u8]), "IMAGE")
            .expect("image");
    }

    db.set_setting("max_images", "5").expect("lower cap");
    let images = db
        .list_history(1000)
        .expect("list")
        .into_iter()
        .filter(|i| i.r#type == "IMAGE")
        .collect::<Vec<_>>();
    assert_eq!(images.len(), 5, "lowering max_images must prune at once");
}

#[test]
fn test_text_add_and_deduplication() {
    let (_temp, db) = create_temp_db_copy();

    let text = "동일한 텍스트 중복 추가 테스트 2026";
    let (id1, updated1) = db.add_item(text, None, "TEXT").expect("add 1");
    assert!(!updated1, "First insert should be new");

    let (id2, updated2) = db.add_item(text, None, "TEXT").expect("add 2");
    assert!(updated2, "Second insert should be update existing");
    assert_eq!(id1, id2, "Item id must be preserved on merge");
}

#[test]
fn test_file_add_and_signature_deduplication() {
    let (_temp, db) = create_temp_db_copy();

    let files = "C:\\Windows\\System32\\cmd.exe\nC:\\Windows\\System32\\calc.exe";
    let (id1, updated1) = db.add_item(files, None, "FILE").expect("add file 1");
    assert!(!updated1);

    // Same files with different whitespace/slashes
    let files_permuted = "c:/windows/system32/calc.exe\nc:/windows/system32/cmd.exe";
    let (id2, updated2) = db
        .add_item(files_permuted, None, "FILE")
        .expect("add file 2");
    assert!(
        updated2,
        "Identical normalized files should merge by signature"
    );
    assert_eq!(id1, id2);
}

#[test]
fn test_image_add_always_creates_new_row() {
    let (_temp, db) = create_temp_db_copy();

    let dummy_img = vec![1, 2, 3, 4, 5];
    let (id1, updated1) = db
        .add_item("이미지 A", Some(&dummy_img), "IMAGE")
        .expect("img 1");
    assert!(!updated1);

    let (id2, updated2) = db
        .add_item("이미지 B", Some(&dummy_img), "IMAGE")
        .expect("img 2");
    assert!(!updated2, "Image items must never overwrite existing rows");
    assert_ne!(id1, id2);
}

#[test]
fn test_replace_text_or_merge() {
    let (_temp, db) = create_temp_db_copy();

    // 1. Add "과일_사과"
    let (id_apple, _) = db.add_item("과일_사과", None, "TEXT").expect("add apple");
    db.toggle_bookmark(id_apple).expect("bookmark apple");
    db.set_note(id_apple, "맛있는 사과").expect("note apple");

    // 2. Add "과일_바나나"
    let (id_banana, _) = db
        .add_item("과일_바나나", None, "TEXT")
        .expect("add banana");
    db.increment_use_count(id_banana).expect("use count banana");

    // 3. Rename "과일_바나나" into "과일_사과" -> Must merge into id_apple and delete id_banana!
    let merged_id = db
        .replace_text_item_or_merge(id_banana, "과일_사과", "TEXT")
        .expect("merge");
    assert_eq!(
        merged_id, id_apple,
        "Target id must be the existing apple id"
    );

    // Verify id_banana is deleted
    let detail_banana = db.get_history_detail(id_banana);
    assert!(detail_banana.is_err(), "Banana row must be deleted");

    // Verify merged metadata on id_apple
    let detail_apple = db.get_history_detail(id_apple).expect("apple detail");
    assert!(detail_apple.bookmark, "Bookmark preserved");
    assert_eq!(detail_apple.note, "맛있는 사과", "Note preserved");
    assert!(detail_apple.use_count >= 1, "Use count merged");
}

#[test]
fn test_replace_text_keeps_position_instead_of_bumping() {
    let (_temp, db) = create_temp_db_copy();

    // Two rows with a second gap so the timestamps visibly differ.
    let (id_old, _) = db.add_item("고정된_옛날글", None, "TEXT").expect("add old");
    std::thread::sleep(std::time::Duration::from_secs(1));
    let (id_new, _) = db.add_item("최신글", None, "TEXT").expect("add new");

    let before = db.get_history_detail(id_old).expect("old detail");
    let updated_id = db
        .replace_text_item_or_merge(id_old, "고친_옛날글", "TEXT")
        .expect("replace");
    assert_eq!(updated_id, id_old);
    let after = db.get_history_detail(id_old).expect("old detail again");
    assert_eq!(after.content, "고친_옛날글");
    assert_eq!(
        after.timestamp, before.timestamp,
        "A palette edit revises in place; only a fresh capture bumps recency"
    );
    // Ordering still puts the untouched newer row ahead of the edited one.
    let listed = db.list_history(100).expect("list");
    let pos = |id: i64| {
        listed
            .iter()
            .position(|item| item.id == id)
            .expect("row listed")
    };
    assert!(
        pos(id_new) < pos(id_old),
        "the edited row must not jump ahead of a newer capture"
    );
}

#[test]
fn test_trash_is_capped_on_clear_all() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Database::open_read_write(dir.path().join("trash_cap.db")).expect("open");
    // Fill past the safety valve, then clear: trash must be cut to the cap.
    for i in 0..(Database::MAX_TRASH_ROWS + 100) {
        db.add_item(&format!("trash-cap-{i}"), None, "TEXT")
            .expect("add");
    }
    let moved = db.soft_delete_all().expect("clear all");
    assert_eq!(moved as i64, Database::MAX_TRASH_ROWS + 100);
    let trash: i64 = db
        .with_conn(|conn| {
            Ok(conn.query_row("SELECT COUNT(*) FROM deleted_history", [], |r| r.get(0))?)
        })
        .expect("count trash");
    assert_eq!(trash, Database::MAX_TRASH_ROWS);
    assert_eq!(db.list_history(10).expect("list").len(), 0);
}

#[test]
fn test_fts_trigger_automatic_update_on_write() {
    let (_temp, db) = create_temp_db_copy();

    let unique_keyword = "유니크트리거검색키워드987654";
    let (item_id, _) = db.add_item(unique_keyword, None, "TEXT").expect("add item");

    // SQLite triggers (history_ai) should automatically index into history_fts!
    let filter = SearchFilter {
        query: unique_keyword.into(),
        ..Default::default()
    };
    let results = db.search_items(&filter).expect("search fts");
    assert!(
        !results.is_empty(),
        "FTS trigger must automatically index newly added item"
    );
    assert_eq!(results[0].id, item_id);
    assert!(results[0].content.contains(unique_keyword));
}

#[test]
fn test_soft_delete_and_restore() {
    let (_temp, db) = create_temp_db_copy();

    let (item_id, _) = db
        .add_item("휴지통삭제복원테스트", None, "TEXT")
        .expect("add");

    // Soft delete
    db.soft_delete(item_id).expect("soft delete");
    assert!(
        db.get_history_detail(item_id).is_err(),
        "Item should be removed from history"
    );

    let trash = db.get_trash().expect("get trash");
    let trash_item = trash
        .iter()
        .find(|t| t.content.contains("휴지통삭제복원테스트"))
        .expect("found in trash");

    // Restore
    let restored_id = db.restore_item(trash_item.id).expect("restore item");
    let restored_detail = db
        .get_history_detail(restored_id)
        .expect("restored item exists in history");
    assert!(restored_detail.content.contains("휴지통삭제복원테스트"));
}

#[test]
fn test_set_collection_assign_and_detach() {
    let (_temp, db) = create_temp_db_copy();

    let (id, _) = db
        .add_item("컬렉션 지정 테스트 항목", None, "TEXT")
        .expect("add");
    let cid = db
        .add_collection("지정 테스트", "📁", "#6366f1")
        .expect("add collection");

    db.set_collection(id, Some(cid)).expect("assign");
    assert_eq!(
        db.get_history_detail(id).expect("detail").collection_id,
        Some(cid)
    );

    db.set_collection(id, None).expect("detach");
    assert_eq!(
        db.get_history_detail(id).expect("detail").collection_id,
        None
    );
}

fn search_ids(db: &Database, query: &str) -> Vec<i64> {
    let filter = SearchFilter {
        query: query.into(),
        ..Default::default()
    };
    let rows = db.search_items(&filter).expect("search");
    rows.into_iter().map(|row| row.id).collect()
}

/// The other tests start from a database that the Python edition created.
fn exercise_every_write(db: &Database) {
    let (id, _) = db.add_item("처음 복사한 글", None, "TEXT").expect("add");
    db.increment_use_count(id).expect("use count");
    assert!(db.toggle_pin(id).expect("pin"));
    assert!(db.toggle_bookmark(id).expect("bookmark"));
    db.set_note(id, "찾을메모").expect("note");
    assert_eq!(search_ids(db, "찾을메모"), [id]);
    let collection = db.add_collection("업무", "", "").expect("collection");
    db.set_collection(id, Some(collection)).expect("assign");
    db.update_url_title(id, "제목").expect("title");
    let id = db
        .replace_text_item_or_merge(id, "바꾼 글", "TEXT")
        .expect("replace");
    assert_eq!(search_ids(db, "바꾼"), [id]);
    assert!(search_ids(db, "처음").is_empty(), "stale index entry");
    db.soft_delete(id).expect("delete");
    assert!(search_ids(db, "바꾼").is_empty());
    let trashed = db.get_trash().expect("trash")[0].id;
    let id = db.restore_item(trashed).expect("restore");
    assert_eq!(search_ids(db, "바꾼"), [id]);
    db.delete_collection(collection).expect("delete collection");
}

#[test]
fn test_new_database_accepts_every_write() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = Database::open_read_write(dir.path().join("new.db")).expect("create");
    exercise_every_write(&db);
}

#[test]
fn test_broken_index_triggers_are_repaired_on_open() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("v10.9.db");
    let db = Database::open_read_write(&path).expect("create");
    // The triggers of databases created by versions up to 10.9.
    db.with_conn(|conn| {
        conn.execute_batch(
            "DROP TRIGGER history_ad;
             DROP TRIGGER history_au;
             CREATE TRIGGER history_ad AFTER DELETE ON history BEGIN
                 INSERT INTO history_fts(history_fts, rowid, content, tags, note, url_title)
                 VALUES ('delete', old.id, old.content, old.tags, old.note, old.url_title);
             END;
             CREATE TRIGGER history_au AFTER UPDATE ON history BEGIN
                 INSERT INTO history_fts(history_fts, rowid, content, tags, note, url_title)
                 VALUES ('delete', old.id, old.content, old.tags, old.note, old.url_title);
                 INSERT INTO history_fts(rowid, content, tags, note, url_title)
                 VALUES (new.id, new.content, new.tags, new.note, new.url_title);
             END;",
        )?;
        Ok(())
    })
    .expect("old triggers");
    let (id, _) = db.add_item("옛 버전에서 복사", None, "TEXT").expect("add");
    assert!(db.toggle_pin(id).is_err(), "the old triggers must fail");
    drop(db);

    let db = Database::open_read_write(&path).expect("reopen");
    assert!(db.toggle_pin(id).expect("pin after repair"));
    exercise_every_write(&db);
}
