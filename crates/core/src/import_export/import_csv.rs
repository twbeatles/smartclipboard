//! CSV import (Single Responsibility: row-layout payloads).
//!
//! Accepts the Python layout (header row skipped, positional columns
//! 내용,유형,시간,고정,사용횟수) and the native layout (named header with
//! content/type/... columns). IMAGE rows are skipped: binaries never
//! round-trip through CSV. Returns (history, snippets, skipped) counts.

use crate::database::file_paths::{
    file_content_from_paths, file_signature_from_paths, normalize_local_file_paths,
};
use crate::database::Database;
use crate::errors::{AppError, Result};

use super::backup::backup_before_import;
use super::import_shared::upsert_import_item;
use super::limits::check_import_size;
use super::normalize::normalize_import_timestamp;
use super::types::{PreparedItem, VALID_ITEM_TYPES};

pub fn import_from_csv(csv_str: &str, db: &Database) -> Result<(usize, usize, usize)> {
    check_import_size(csv_str.len())?;
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .trim(csv::Trim::Fields)
        .has_headers(true)
        .from_reader(csv_str.as_bytes());
    let header = reader
        .headers()
        .map_err(|e| AppError::Internal(format!("Invalid CSV header: {}", e)))?
        .clone();
    let lower: Vec<String> = header.iter().map(|h| h.trim().to_lowercase()).collect();
    let native = lower.iter().any(|h| h == "content");
    let col = |names: &[&str]| lower.iter().position(|h| names.contains(&h.as_str()));
    let (c_content, c_type, c_time, c_pinned, c_use) = if native {
        (
            col(&["content", "내용"]),
            col(&["type", "유형"]),
            col(&["timestamp", "시간", "time"]),
            col(&["pinned", "고정"]),
            col(&["use_count", "사용횟수"]),
        )
    } else {
        (Some(0), Some(1), Some(2), Some(3), Some(4))
    };

    backup_before_import(db);

    let mut imported = 0usize;
    let mut skipped = 0usize;

    db.with_conn(|conn| {
        conn.execute("BEGIN IMMEDIATE", [])?;
        let outcome: Result<()> = (|| {
            for record in reader.records() {
                let rec =
                    record.map_err(|e| AppError::Internal(format!("Invalid CSV row: {}", e)))?;
                let get = |idx: Option<usize>| idx.and_then(|i| rec.get(i)).unwrap_or("").trim();

                let raw_type = get(c_type);
                let type_tag = if raw_type.is_empty() {
                    "TEXT".to_string()
                } else if VALID_ITEM_TYPES.contains(&raw_type) {
                    raw_type.to_string()
                } else {
                    "TEXT".to_string()
                };
                if type_tag == "IMAGE" {
                    skipped += 1;
                    continue;
                }

                let raw_content = get(c_content);
                let (content, file_path, file_signature) = if type_tag == "FILE" {
                    let paths = normalize_local_file_paths(
                        &raw_content.lines().map(str::to_string).collect::<Vec<_>>(),
                    );
                    if paths.is_empty() {
                        skipped += 1;
                        continue;
                    }
                    let sig = file_signature_from_paths(&paths);
                    let first = paths.first().cloned().unwrap_or_default();
                    (file_content_from_paths(&paths), first, sig)
                } else {
                    (raw_content.to_string(), String::new(), String::new())
                };
                if content.is_empty() {
                    skipped += 1;
                    continue;
                }

                let pinned = matches!(
                    get(c_pinned).to_lowercase().as_str(),
                    "1" | "true" | "yes" | "on" | "예" | "y"
                );
                let use_count: i64 = get(c_use).parse::<i64>().unwrap_or(0).max(0);
                let pin_order = if pinned {
                    conn.query_row(
                        "SELECT COALESCE(MAX(pin_order), -1) + 1 FROM history WHERE pinned = 1",
                        [],
                        |row| row.get(0),
                    )?
                } else {
                    0
                };

                upsert_import_item(
                    conn,
                    &PreparedItem {
                        content,
                        image_data: None,
                        type_tag,
                        timestamp: normalize_import_timestamp(Some(get(c_time))),
                        tags: String::new(),
                        note: String::new(),
                        bookmark: 0,
                        collection_id: None,
                        pinned: i64::from(pinned),
                        pin_order,
                        use_count,
                        url_title: String::new(),
                        file_path,
                        file_signature,
                    },
                )?;
                imported += 1;
            }
            Ok(())
        })();
        match outcome {
            Ok(()) => {
                conn.execute("COMMIT", [])?;
                Ok(())
            }
            Err(e) => {
                let _ = conn.execute("ROLLBACK", []);
                Err(e)
            }
        }
    })?;

    if skipped > 0 {
        tracing::warn!("CSV import skipped {} rows", skipped);
    }
    Ok((imported, 0, skipped))
}
