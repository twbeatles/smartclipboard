//! Per-row flag edits (Single Responsibility: pin/bookmark/note/etc.).

use rusqlite::params;

use crate::database::Database;
use crate::errors::{AppError, Result};

impl Database {
    pub fn toggle_pin(&self, item_id: i64) -> Result<bool> {
        self.with_conn(|conn| {
            let curr: Option<i64> = conn
                .query_row(
                    "SELECT pinned FROM history WHERE id = ?",
                    params![item_id],
                    |r| r.get(0),
                )
                .ok();

            if let Some(status) = curr {
                let new_status = if status == 1 { 0 } else { 1 };
                if new_status == 1 {
                    let next_order: i64 = conn.query_row(
                        "SELECT COALESCE(MAX(pin_order), -1) + 1 FROM history WHERE pinned = 1",
                        [],
                        |r| r.get(0),
                    )?;
                    conn.execute(
                        "UPDATE history SET pinned = 1, pin_order = ? WHERE id = ?",
                        params![next_order, item_id],
                    )?;
                } else {
                    conn.execute(
                        "UPDATE history SET pinned = 0, pin_order = 0 WHERE id = ?",
                        params![item_id],
                    )?;
                }
                Ok(new_status == 1)
            } else {
                Err(AppError::NotFound(format!("Item not found: {}", item_id)))
            }
        })
    }

    pub fn toggle_bookmark(&self, item_id: i64) -> Result<bool> {
        self.with_conn(|conn| {
            let curr: i64 = conn.query_row(
                "SELECT bookmark FROM history WHERE id = ?",
                params![item_id],
                |r| r.get(0),
            )?;
            let new_bm = if curr == 1 { 0 } else { 1 };
            conn.execute(
                "UPDATE history SET bookmark = ? WHERE id = ?",
                params![new_bm, item_id],
            )?;
            Ok(new_bm == 1)
        })
    }

    pub fn increment_use_count(&self, item_id: i64) -> Result<()> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE history SET use_count = use_count + 1 WHERE id = ?",
                params![item_id],
            )?;
            Ok(())
        })
    }

    pub fn set_note(&self, item_id: i64, note: &str) -> Result<()> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE history SET note = ? WHERE id = ?",
                params![note, item_id],
            )?;
            Ok(())
        })
    }

    /// Assign an item to a collection, or detach it with `None`.
    pub fn set_collection(&self, item_id: i64, collection_id: Option<i64>) -> Result<()> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE history SET collection_id = ? WHERE id = ?",
                params![collection_id, item_id],
            )?;
            Ok(())
        })
    }
}
