//! Retention caps (Single Responsibility: history/image bounds).
//!
//! Pinned rows are always kept; deletions are permanent (Python parity).
//! The image cap keeps blobs bounded no matter how high the overall
//! history cap is raised.

use rusqlite::params;

use crate::database::Database;
use crate::errors::Result;

impl Database {
    /// Default cap for history rows (Python parity: 500, tunable via settings).
    pub fn max_history_limit(&self) -> i64 {
        self.get_setting("max_history")
            .ok()
            .flatten()
            .and_then(|v| v.trim().parse::<i64>().ok())
            .filter(|&n| n > 0)
            .unwrap_or(500)
    }

    /// Deletes oldest non-pinned rows beyond the history cap.
    /// Pinned rows are always kept; deletions are permanent (Python parity).
    pub fn enforce_history_limit(&self) -> Result<usize> {
        let max = self.max_history_limit();
        self.with_conn(|conn| {
            let count: i64 =
                conn.query_row("SELECT COUNT(*) FROM history WHERE pinned != 1", [], |r| {
                    r.get(0)
                })?;
            if count <= max {
                return Ok(0);
            }
            let deleted = conn.execute(
                "DELETE FROM history WHERE id IN (SELECT id FROM history \
                 WHERE pinned != 1 ORDER BY timestamp ASC, id ASC LIMIT ?)",
                params![count - max],
            )?;
            Ok(deleted)
        })
    }

    /// Default cap for stored image rows (tunable via settings).
    pub fn max_image_limit(&self) -> i64 {
        self.get_setting("max_images")
            .ok()
            .flatten()
            .and_then(|v| v.trim().parse::<i64>().ok())
            .filter(|&n| n >= 0)
            .unwrap_or(20)
    }

    /// Deletes oldest non-pinned IMAGE rows beyond the image cap.
    /// Pinned images are always kept; deletions are permanent, mirroring
    /// the history cap. Keeps image blobs bounded no matter how high the
    /// overall history cap is raised.
    pub fn enforce_image_limit(&self) -> Result<usize> {
        let max = self.max_image_limit();
        self.with_conn(|conn| {
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM history WHERE type = 'IMAGE' AND pinned != 1",
                [],
                |r| r.get(0),
            )?;
            if count <= max {
                return Ok(0);
            }
            let deleted = conn.execute(
                "DELETE FROM history WHERE id IN (SELECT id FROM history \
                 WHERE type = 'IMAGE' AND pinned != 1 ORDER BY timestamp ASC, id ASC LIMIT ?)",
                params![count - max],
            )?;
            Ok(deleted)
        })
    }
}
