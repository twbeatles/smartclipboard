//! CSV export (Single Responsibility: text-row writer; IMAGE rows skipped).

use crate::database::Database;
use crate::errors::{AppError, Result};

use super::limits::{check_export_size, export_size_estimate};

/// Export text history items to CSV string
pub fn export_to_csv(db: &Database) -> Result<String> {
    // CSV skips IMAGE rows, so blobs are excluded from the bound.
    check_export_size(export_size_estimate(db, false)?)?;
    let items = db.list_history_all()?;
    let mut wtr = csv::Writer::from_writer(vec![]);

    // Header
    wtr.write_record([
        "id",
        "type",
        "timestamp",
        "content",
        "tags",
        "note",
        "bookmark",
    ])
    .map_err(|e| AppError::Internal(e.to_string()))?;

    for item in items {
        if item.r#type != "IMAGE" {
            wtr.write_record([
                item.id.to_string(),
                item.r#type,
                item.timestamp,
                item.content,
                item.tags,
                item.note,
                if item.bookmark {
                    "1".into()
                } else {
                    "0".into()
                },
            ])
            .map_err(|e| AppError::Internal(e.to_string()))?;
        }
    }

    let bytes = wtr
        .into_inner()
        .map_err(|e| AppError::Internal(e.to_string()))?;
    check_export_size(bytes.len() as u64)?;
    String::from_utf8(bytes).map_err(|e| AppError::Internal(e.to_string()))
}
