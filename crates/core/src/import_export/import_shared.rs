//! Import helpers shared by the JSON and CSV importers
//! (Single Responsibility: collection/snippet/item upserts).
//!
//! Collections are remapped by name, FILE signatures are rebuilt, and
//! duplicates merge the same way the live capture path does.

use std::collections::HashMap;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use rusqlite::OptionalExtension;

use crate::database::file_paths::{
    file_content_from_paths, file_signature_from_paths, normalize_local_file_paths,
};
use crate::errors::Result;

use super::normalize::{
    collection_key, import_bool, import_nonnegative, normalize_import_timestamp,
};
use super::types::{PreparedItem, MAX_IMAGE_IMPORT_BYTES, VALID_ITEM_TYPES};

/// Imports collection entries, reusing same-named collections.
/// Returns (native id map, legacy id map) for item remapping.
pub(crate) fn import_collection_entries(
    conn: &rusqlite::Connection,
    entries: &[serde_json::Value],
) -> Result<(HashMap<i64, i64>, HashMap<i64, i64>)> {
    let mut native_map = HashMap::new();
    let mut legacy_map = HashMap::new();
    for entry in entries {
        let name = entry
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim();
        if name.is_empty() {
            tracing::warn!("Skipping collection with empty name");
            continue;
        }
        let icon = entry
            .get("icon")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("📁");
        let color = entry
            .get("color")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("#6366f1");

        let existing: Option<i64> = conn
            .query_row(
                "SELECT id FROM collections WHERE name = ?",
                rusqlite::params![name],
                |row| row.get(0),
            )
            .optional()?;
        let real_id = match existing {
            Some(id) => id,
            None => {
                conn.execute(
                    "INSERT INTO collections (name, icon, color, created_at) \
                     VALUES (?, ?, ?, datetime('now', 'localtime'))",
                    rusqlite::params![name, icon, color],
                )?;
                conn.last_insert_rowid()
            }
        };
        if let Some(native_id) = entry.get("id").and_then(serde_json::Value::as_i64) {
            native_map.insert(native_id, real_id);
        }
        if let Some(legacy_id) = collection_key(entry.get("legacy_id")) {
            legacy_map.insert(legacy_id, real_id);
        }
    }
    Ok((native_map, legacy_map))
}

/// Imports one snippet entry. Returns true when a row was added.
/// Existing (name, content) pairs are reused instead of duplicated.
pub(crate) fn import_snippet_entry(
    conn: &rusqlite::Connection,
    entry: &serde_json::Value,
) -> Result<bool> {
    let name = entry
        .get("name")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .trim();
    let content = entry
        .get("content")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    if name.is_empty() || content.is_empty() {
        tracing::warn!("Skipping snippet with empty name or content");
        return Ok(false);
    }
    let shortcut = entry.get("shortcut").and_then(serde_json::Value::as_str);
    let category = entry
        .get("category")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("일반");

    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM snippets WHERE name = ? AND content = ?",
            rusqlite::params![name, content],
            |row| row.get(0),
        )
        .optional()?;
    if existing.is_some() {
        return Ok(false);
    }
    // A colliding shortcut must skip the row, not abort the whole import:
    // the UNIQUE index would otherwise roll back every valid row with it.
    if let Some(sc) = shortcut {
        let sc = sc.trim();
        if !sc.is_empty() {
            let clash: Option<i64> = conn
                .query_row(
                    "SELECT id FROM snippets WHERE shortcut = ?",
                    rusqlite::params![sc],
                    |row| row.get(0),
                )
                .optional()?;
            if clash.is_some() {
                tracing::warn!("Skipping snippet with colliding shortcut: {}", sc);
                return Ok(false);
            }
        }
    }
    conn.execute(
        "INSERT INTO snippets (name, content, shortcut, category, created_at) \
         VALUES (?, ?, ?, ?, datetime('now', 'localtime'))",
        rusqlite::params![name, content, shortcut, category],
    )?;
    Ok(true)
}

/// Validates and normalizes one JSON item. Returns None for rows that must
/// be skipped (bad image, no usable FILE paths, empty content).
pub(crate) fn prepare_json_item(
    item: &serde_json::Value,
    native_map: &HashMap<i64, i64>,
    legacy_map: &HashMap<i64, i64>,
    collections_present: bool,
) -> Option<PreparedItem> {
    let raw_type = item
        .get("type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("TEXT");
    let type_tag = if VALID_ITEM_TYPES.contains(&raw_type) {
        raw_type.to_string()
    } else {
        "TEXT".to_string()
    };

    let image_data = if type_tag == "IMAGE" {
        let b64 = item
            .get("image_data_b64")
            .or_else(|| item.get("image_data"))
            .and_then(serde_json::Value::as_str)?;
        let bytes = BASE64.decode(b64).ok()?;
        if bytes.is_empty() || bytes.len() > MAX_IMAGE_IMPORT_BYTES {
            return None;
        }
        Some(bytes)
    } else {
        None
    };

    let mut file_paths_norm: Vec<String> = Vec::new();
    let mut content = item
        .get("content")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_string();
    if type_tag == "FILE" {
        let mut candidates: Vec<String> = Vec::new();
        if let Some(arr) = item.get("file_paths").and_then(serde_json::Value::as_array) {
            for e in arr {
                if let Some(s) = e.as_str() {
                    candidates.push(s.to_string());
                }
            }
        }
        if candidates.is_empty() {
            candidates = content.lines().map(str::to_string).collect();
        }
        file_paths_norm = normalize_local_file_paths(&candidates);
        if file_paths_norm.is_empty() {
            return None;
        }
        content = file_content_from_paths(&file_paths_norm);
    }
    if content.is_empty() && image_data.is_none() {
        return None;
    }
    if type_tag == "IMAGE" && content.is_empty() {
        content = "[이미지 캡처]".to_string();
    }

    let collection_id = match item.get("collection_id") {
        None => None,
        Some(v) => {
            if !collections_present {
                None
            } else {
                collection_key(Some(v))
                    .and_then(|k| legacy_map.get(&k).or_else(|| native_map.get(&k)).copied())
            }
        }
    };

    Some(PreparedItem {
        content,
        timestamp: normalize_import_timestamp(
            item.get("timestamp").and_then(serde_json::Value::as_str),
        ),
        tags: item
            .get("tags")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_string(),
        note: item
            .get("note")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_string(),
        bookmark: import_bool(item.get("bookmark")).unwrap_or(0),
        collection_id,
        pinned: import_bool(item.get("pinned")).unwrap_or(0),
        pin_order: import_nonnegative(item.get("pin_order")).unwrap_or(0),
        use_count: import_nonnegative(item.get("use_count")).unwrap_or(0),
        url_title: item
            .get("url_title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_string(),
        file_path: file_paths_norm.first().cloned().unwrap_or_default(),
        file_signature: if type_tag == "FILE" {
            file_signature_from_paths(&file_paths_norm)
        } else {
            String::new()
        },
        type_tag,
        image_data,
    })
}

/// Inserts a prepared item, merging into an existing duplicate the same way
/// the live capture path does (content/signature match refreshes the row).
pub(crate) fn upsert_import_item(conn: &rusqlite::Connection, item: &PreparedItem) -> Result<()> {
    let existing: Option<i64> = if item.type_tag == "FILE" {
        conn.query_row(
            "SELECT id FROM history WHERE type = 'FILE' AND file_signature = ? \
             ORDER BY timestamp DESC, id DESC LIMIT 1",
            rusqlite::params![item.file_signature],
            |row| row.get(0),
        )
        .optional()?
    } else if item.type_tag == "IMAGE" {
        None
    } else {
        conn.query_row(
            "SELECT id FROM history WHERE content = ? AND type NOT IN ('IMAGE', 'FILE') \
             ORDER BY timestamp DESC, id DESC LIMIT 1",
            rusqlite::params![item.content],
            |row| row.get(0),
        )
        .optional()?
    };

    match existing {
        Some(id) => {
            conn.execute(
                "UPDATE history SET content = ?, image_data = NULL, type = ?, timestamp = ?, \
                 file_path = ?, file_signature = ?, tags = ?, note = ?, bookmark = ?, \
                 collection_id = ?, pinned = ?, pin_order = ?, use_count = ?, url_title = ? \
                 WHERE id = ?",
                rusqlite::params![
                    item.content,
                    item.type_tag,
                    item.timestamp,
                    item.file_path,
                    item.file_signature,
                    item.tags,
                    item.note,
                    item.bookmark,
                    item.collection_id,
                    item.pinned,
                    item.pin_order,
                    item.use_count,
                    item.url_title,
                    id
                ],
            )?;
        }
        None => {
            conn.execute(
                "INSERT INTO history (content, image_data, type, timestamp, tags, note, bookmark, \
                 collection_id, pinned, pin_order, use_count, url_title, file_path, file_signature) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                rusqlite::params![
                    item.content,
                    item.image_data,
                    item.type_tag,
                    item.timestamp,
                    item.tags,
                    item.note,
                    item.bookmark,
                    item.collection_id,
                    item.pinned,
                    item.pin_order,
                    item.use_count,
                    item.url_title,
                    item.file_path,
                    item.file_signature
                ],
            )?;
        }
    }
    Ok(())
}
