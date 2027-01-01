//! Trash lifecycle (Single Responsibility: soft-delete/restore/purge).
//!
//! Soft-deleted rows move to `deleted_history` with a 7-day retention;
//! pinned rows survive `soft_delete_all`. One transaction per op: any
//! failure rolls everything back.

use rusqlite::params;

use crate::database::Database;
use crate::errors::{AppError, Result};

use super::helpers::current_timestamp;

impl Database {
    /// Soft delete an item by moving to deleted_history (7-day retention)
    pub fn soft_delete(&self, item_id: i64) -> Result<()> {
        self.with_write(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, content, image_data, type, timestamp, tags, note, bookmark, \
                 collection_id, pinned, pin_order, use_count, url_title, file_path, file_signature \
                 FROM history WHERE id = ?",
            )?;
            let mut rows = stmt.query(params![item_id])?;

            if let Some(row) = rows.next()? {
                let content: Option<String> = row.get(1)?;
                let image_data: Option<Vec<u8>> = row.get(2)?;
                let type_tag: String = row.get(3)?;
                let timestamp: Option<String> = row.get(4)?;
                let tags: Option<String> = row.get(5)?;
                let note: Option<String> = row.get(6)?;
                let bookmark: i64 = row.get(7)?;
                let collection_id: Option<i64> = row.get(8)?;
                let pinned: i64 = row.get(9)?;
                let pin_order: i64 = row.get(10)?;
                let use_count: i64 = row.get(11)?;
                let url_title: Option<String> = row.get(12)?;
                let file_path: Option<String> = row.get(13)?;
                let file_signature: Option<String> = row.get(14)?;
                let deleted_at = current_timestamp();

                // 7 days expiration
                let expires_at = {
                    let now = chrono::Local::now();
                    let exp = now + chrono::Duration::days(7);
                    exp.format("%Y-%m-%d %H:%M:%S").to_string()
                };

                conn.execute(
                    "INSERT INTO deleted_history (original_id, content, image_data, type, \
                     original_timestamp, tags, note, bookmark, collection_id, pinned, pin_order, \
                     use_count, url_title, deleted_at, expires_at, file_path, file_signature) \
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    params![
                        item_id,
                        content,
                        image_data,
                        type_tag,
                        timestamp,
                        tags,
                        note,
                        bookmark,
                        collection_id,
                        pinned,
                        pin_order,
                        use_count,
                        url_title,
                        deleted_at,
                        expires_at,
                        file_path,
                        file_signature
                    ],
                )?;

                conn.execute("DELETE FROM history WHERE id = ?", params![item_id])?;
                Ok(())
            } else {
                Err(AppError::NotFound(format!("Item not found: {}", item_id)))
            }
        })
    }

    /// Safety valve for pathological clear-all loops: the 7-day purge is
    /// the primary bound, but repeated full clears within a week could
    /// otherwise pile up at `max_history` rows per clear.
    pub const MAX_TRASH_ROWS: i64 = 5000;

    /// Move every non-pinned history row to the trash (7-day retention).
    /// Pinned rows stay. One transaction: any failure rolls everything back.
    pub fn soft_delete_all(&self) -> Result<usize> {
        self.with_write(|conn| {
            let deleted_at = current_timestamp();
            let expires_at = {
                let exp = chrono::Local::now() + chrono::Duration::days(7);
                exp.format("%Y-%m-%d %H:%M:%S").to_string()
            };
            let moved = conn.execute(
                "INSERT INTO deleted_history (original_id, content, image_data, type, \
                 original_timestamp, tags, note, bookmark, collection_id, pinned, pin_order, \
                 use_count, url_title, deleted_at, expires_at, file_path, file_signature) \
                 SELECT id, content, image_data, type, timestamp, tags, note, bookmark, \
                 collection_id, pinned, pin_order, use_count, url_title, ?, ?, file_path, file_signature \
                 FROM history WHERE pinned != 1",
                params![deleted_at, expires_at],
            )?;
            conn.execute("DELETE FROM history WHERE pinned != 1", [])?;
            // Keep only the newest trash: lexical `deleted_at` matches the
            // `%Y-%m-%d %H:%M:%S` layout, with `id` breaking same-second ties.
            conn.execute(
                "DELETE FROM deleted_history WHERE id NOT IN \
                 (SELECT id FROM deleted_history \
                  ORDER BY deleted_at DESC, id DESC LIMIT ?)",
                params![Self::MAX_TRASH_ROWS],
            )?;
            Ok(moved)
        })
    }

    /// Restore item from deleted_history back to history
    pub fn restore_item(&self, deleted_id: i64) -> Result<i64> {
        self.with_write(|conn| {
            let mut stmt = conn.prepare(
                "SELECT original_id, content, image_data, type, original_timestamp, tags, note, \
                 bookmark, collection_id, pinned, pin_order, use_count, url_title, file_path, file_signature \
                 FROM deleted_history WHERE id = ?"
            )?;
            let mut rows = stmt.query(params![deleted_id])?;

            if let Some(row) = rows.next()? {
                let content: Option<String> = row.get(1)?;
                let image_data: Option<Vec<u8>> = row.get(2)?;
                let type_tag: String = row.get(3)?;
                let timestamp: Option<String> = row.get(4)?;
                let tags: Option<String> = row.get(5)?;
                let note: Option<String> = row.get(6)?;
                let bookmark: i64 = row.get(7)?;
                let collection_id: Option<i64> = row.get(8)?;
                let pinned: i64 = row.get(9)?;
                let pin_order: i64 = row.get(10)?;
                let use_count: i64 = row.get(11)?;
                let url_title: Option<String> = row.get(12)?;
                let file_path: Option<String> = row.get(13)?;
                let file_signature: Option<String> = row.get(14)?;

                // A collection deleted while the item was in trash must not
                // leave a dangling reference behind.
                let collection_id = match collection_id {
                    Some(cid) => {
                        let exists: bool = conn.query_row(
                            "SELECT EXISTS(SELECT 1 FROM collections WHERE id = ?)",
                            params![cid],
                            |r| r.get(0),
                        )?;
                        if exists { Some(cid) } else { None }
                    }
                    None => None,
                };

                conn.execute(
                    "INSERT INTO history (content, image_data, type, timestamp, tags, note, bookmark, \
                     collection_id, pinned, pin_order, use_count, url_title, file_path, file_signature) \
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    params![
                        content,
                        image_data,
                        type_tag,
                        timestamp,
                        tags,
                        note,
                        bookmark,
                        collection_id,
                        pinned,
                        pin_order,
                        use_count,
                        url_title,
                        file_path,
                        file_signature
                    ],
                )?;

                let new_id = conn.last_insert_rowid();
                conn.execute("DELETE FROM deleted_history WHERE id = ?", params![deleted_id])?;
                Ok(new_id)
            } else {
                Err(AppError::NotFound(format!("Trash item not found: {}", deleted_id)))
            }
        })
    }

    pub fn permanent_delete(&self, deleted_id: i64) -> Result<()> {
        self.with_conn(|conn| {
            conn.execute(
                "DELETE FROM deleted_history WHERE id = ?",
                params![deleted_id],
            )?;
            Ok(())
        })
    }

    /// Permanently removes trash rows past their 7-day retention.
    /// Legacy rows may lack an expiry: backfill it from the deletion time
    /// so the same retention applies to them. This only fills in missing
    /// values and never moves an existing expiry.
    pub fn purge_expired_trash(&self) -> Result<usize> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE deleted_history SET expires_at = datetime(deleted_at, '+7 days') \
                 WHERE (expires_at IS NULL OR expires_at = '') \
                 AND deleted_at IS NOT NULL AND deleted_at != ''",
                [],
            )?;
            let deleted = conn.execute(
                "DELETE FROM deleted_history WHERE expires_at IS NOT NULL \
                 AND expires_at != '' AND expires_at < datetime('now', 'localtime')",
                [],
            )?;
            // Rows without even a deletion time cannot age out; count them
            // for diagnosis instead of deleting blindly.
            let ageless: i64 = conn.query_row(
                "SELECT COUNT(*) FROM deleted_history \
                 WHERE (deleted_at IS NULL OR deleted_at = '') \
                 AND (expires_at IS NULL OR expires_at = '')",
                [],
                |row| row.get(0),
            )?;
            if ageless > 0 {
                tracing::debug!(
                    "Trash rows without deletion time are kept (no retention basis): {}",
                    ageless
                );
            }
            Ok(deleted)
        })
    }
}
