//! Fetched page-title write-back (Single Responsibility: `url_title`).
//!
//! `update_url_title_if_current` is the stale-result guard, mirroring the
//! Python manager: the title lands only when the row still starts with the
//! requested URL.

use rusqlite::{params, OptionalExtension};

use crate::database::Database;
use crate::errors::Result;

impl Database {
    /// Set the fetched page title for a history row.
    /// Returns true when exactly one row was updated.
    pub fn update_url_title(&self, item_id: i64, title: &str) -> Result<bool> {
        self.with_conn(|conn| {
            let changed = conn.execute(
                "UPDATE history SET url_title = ? WHERE id = ?",
                params![title, item_id],
            )?;
            Ok(changed == 1)
        })
    }

    /// Set the fetched page title only when the row still starts with the
    /// requested URL (stale-result guard, mirroring the Python manager).
    pub fn update_url_title_if_current(
        &self,
        item_id: i64,
        request_url: &str,
        title: &str,
    ) -> Result<bool> {
        if item_id <= 0 || title.is_empty() {
            return Ok(false);
        }
        let current: Option<String> = self.with_conn(|conn| {
            Ok(conn
                .query_row(
                    "SELECT content FROM history WHERE id = ?",
                    params![item_id],
                    |row| row.get::<_, Option<String>>(0),
                )
                .optional()
                .map(|opt| opt.flatten())?)
        })?;
        let current = match current {
            Some(content) => content,
            None => return Ok(false),
        };
        if crate::clipboard::fetch_title::extract_first_url(&current).as_deref()
            != Some(request_url)
        {
            return Ok(false);
        }
        self.update_url_title(item_id, title)
    }
}
