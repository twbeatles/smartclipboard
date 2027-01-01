//! JSON import (Single Responsibility: `history`/`items` payloads).
//!
//! Accepts both the native payload (`history` array) and the Python migration
//! payload (`items` array with `collections` legacy metadata). Collections are
//! remapped by name, FILE signatures are rebuilt, a pre-import backup is
//! attempted, and the whole import runs as one transaction that rolls back on
//! any hard failure. Invalid rows are skipped with a warning instead of
//! aborting the import. Returns (history, snippets, skipped) counts.

use std::collections::HashMap;

use crate::database::Database;
use crate::errors::{AppError, Result};

use super::backup::backup_before_import;
use super::import_shared::{
    import_collection_entries, import_snippet_entry, prepare_json_item, upsert_import_item,
};
use super::limits::check_import_size;

pub fn import_from_json(json_str: &str, db: &Database) -> Result<(usize, usize, usize)> {
    check_import_size(json_str.len())?;
    let root: serde_json::Value = serde_json::from_str(json_str)
        .map_err(|e| AppError::Internal(format!("Invalid JSON format: {}", e)))?;
    let obj = root
        .as_object()
        .ok_or_else(|| AppError::Internal("JSON import payload must be an object".into()))?;

    let items = obj
        .get("items")
        .or_else(|| obj.get("history"))
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| {
            AppError::Internal("JSON import payload must contain an items list".into())
        })?;
    let collections = obj.get("collections").and_then(serde_json::Value::as_array);
    let collections_present = collections
        .map(|entries| !entries.is_empty())
        .unwrap_or(false);
    let snippets = obj.get("snippets").and_then(serde_json::Value::as_array);

    backup_before_import(db);

    let mut imported_history = 0usize;
    let mut imported_snippets = 0usize;
    let mut skipped = 0usize;

    db.with_conn(|conn| {
        conn.execute("BEGIN IMMEDIATE", [])?;
        let outcome: Result<()> = (|| {
            let (native_map, legacy_map) = match collections {
                Some(entries) => import_collection_entries(conn, entries)?,
                None => (HashMap::new(), HashMap::new()),
            };

            if let Some(entries) = snippets {
                for entry in entries {
                    if import_snippet_entry(conn, entry)? {
                        imported_snippets += 1;
                    } else {
                        skipped += 1;
                    }
                }
            }

            for item in items {
                match prepare_json_item(item, &native_map, &legacy_map, collections_present) {
                    Some(prepared) => {
                        upsert_import_item(conn, &prepared)?;
                        imported_history += 1;
                    }
                    None => skipped += 1,
                }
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
        tracing::warn!("JSON import skipped {} invalid rows", skipped);
    }
    Ok((imported_history, imported_snippets, skipped))
}
