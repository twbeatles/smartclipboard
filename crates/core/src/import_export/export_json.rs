//! JSON export (Single Responsibility: native payload writer).

use crate::database::Database;
use crate::errors::{AppError, Result};

use super::limits::{check_export_size, export_size_estimate};
use super::types::{ExportData, ExportHistoryItem};

/// Export full database to JSON string matching Python's json_codec format
pub fn export_to_json(db: &Database) -> Result<String> {
    // Refuse before loading a single blob: the estimate is authoritative
    // for the reject path, the finished length for the accept path.
    check_export_size(export_size_estimate(db, true)?)?;
    let collections = db.get_collections()?;
    let snippets = db.get_snippets()?;

    let history_items = db.list_history_all()?;
    let mut export_history = Vec::with_capacity(history_items.len());

    for item in history_items {
        let detail = db.get_history_detail(item.id)?;
        export_history.push(ExportHistoryItem {
            id: detail.id,
            content: detail.content,
            image_data: detail.image_data_base64,
            r#type: detail.r#type,
            timestamp: detail.timestamp,
            tags: detail.tags,
            note: detail.note,
            bookmark: if detail.bookmark { 1 } else { 0 },
            collection_id: detail.collection_id,
            pinned: if detail.pinned { 1 } else { 0 },
            pin_order: detail.pin_order,
            use_count: detail.use_count,
            url_title: detail.url_title,
        });
    }

    let data = ExportData {
        version: 1,
        app_version: "10.7.0".into(),
        export_date: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        item_count: export_history.len(),
        history: export_history,
        collections,
        snippets,
    };

    let text =
        serde_json::to_string_pretty(&data).map_err(|e| AppError::Internal(e.to_string()))?;
    check_export_size(text.len() as u64)?;
    Ok(text)
}
