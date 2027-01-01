//! Import/export size bounds (Single Responsibility: payload caps).
//!
//! Per-image rows are capped separately (`MAX_IMAGE_IMPORT_BYTES` in
//! [`super::types`]); these cap the whole payload so a base64-heavy export
//! cannot spike memory by reading it all at once.

use crate::database::Database;
use crate::errors::{AppError, Result};

/// Upper bound for one import payload.
pub const MAX_IMPORT_BYTES: usize = 100 * 1024 * 1024;

/// Upper bound for one export payload. Exports assemble a single in-memory
/// string, so an unbounded database would spike memory and hold the single
/// DB connection while building it.
pub const MAX_EXPORT_BYTES: usize = 100 * 1024 * 1024;

/// Rejects an export payload over the cap. Used twice: once on a cheap
/// SQL estimate before any blob is loaded, and once on the finished text.
pub fn check_export_size(len: u64) -> Result<()> {
    if len > MAX_EXPORT_BYTES as u64 {
        return Err(AppError::Internal(format!(
            "Export payload is too large ({} bytes, limit {} bytes)",
            len, MAX_EXPORT_BYTES
        )));
    }
    Ok(())
}

/// Cheap upper bound for an export without loading any blob: total content
/// bytes plus per-row framing overhead, with image bytes doubled for the
/// Base64 inflation JSON applies. Callers pass `include_images = false`
/// for formats that skip binaries (CSV, Markdown).
pub fn export_size_estimate(db: &Database, include_images: bool) -> Result<u64> {
    let (rows, content_bytes, image_bytes): (i64, i64, i64) = db.with_conn(|conn| {
        let row: (i64, i64, i64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(LENGTH(content)), 0), \
             COALESCE(SUM(LENGTH(image_data)), 0) FROM history",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        Ok(row)
    })?;
    let rows = rows.max(0) as u64;
    let content = content_bytes.max(0) as u64;
    let images = image_bytes.max(0) as u64;
    // Per-row framing (JSON keys, CSV columns, Markdown fences), rounded up.
    let mut estimate = content.saturating_add(rows.saturating_mul(1024));
    if include_images {
        estimate = estimate.saturating_add(images.saturating_mul(2));
    }
    Ok(estimate)
}

/// Rejects an oversized import payload before parsing it.
pub fn check_import_size(len: usize) -> Result<()> {
    if len > MAX_IMPORT_BYTES {
        return Err(AppError::Internal(format!(
            "Import payload is too large ({} bytes, limit {} bytes)",
            len, MAX_IMPORT_BYTES
        )));
    }
    Ok(())
}
