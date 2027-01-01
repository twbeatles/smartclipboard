//! Shared import/export data shapes (Single Responsibility: payload types).

use serde::{Deserialize, Serialize};

use crate::database::{Collection, Snippet};

#[derive(Debug, Serialize, Deserialize)]
pub struct ExportData {
    pub version: u32,
    pub app_version: String,
    pub export_date: String,
    pub item_count: usize,
    pub history: Vec<ExportHistoryItem>,
    pub collections: Vec<Collection>,
    pub snippets: Vec<Snippet>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ExportHistoryItem {
    pub id: i64,
    pub content: String,
    pub image_data: Option<String>, // Base64
    pub r#type: String,
    pub timestamp: String,
    pub tags: String,
    pub note: String,
    pub bookmark: i64,
    pub collection_id: Option<i64>,
    pub pinned: i64,
    pub pin_order: i64,
    pub use_count: i64,
    pub url_title: String,
}

/// One validated import row, ready for upsert. Built by `prepare_json_item`
/// (JSON) or inline by the CSV importer; consumed by `upsert_import_item`.
pub(crate) struct PreparedItem {
    pub content: String,
    pub image_data: Option<Vec<u8>>,
    pub type_tag: String,
    pub timestamp: String,
    pub tags: String,
    pub note: String,
    pub bookmark: i64,
    pub collection_id: Option<i64>,
    pub pinned: i64,
    pub pin_order: i64,
    pub use_count: i64,
    pub url_title: String,
    pub file_path: String,
    pub file_signature: String,
}

pub(crate) const VALID_ITEM_TYPES: &[&str] = &["TEXT", "LINK", "IMAGE", "CODE", "COLOR", "FILE"];
pub(crate) const MAX_IMAGE_IMPORT_BYTES: usize = 5 * 1024 * 1024;
