//! Result-file protocol (Single Responsibility: atomic record/consume).
//!
//! The helper records the apply outcome next to the staging root; the next
//! startup reads and consumes it. A corrupt file is kept for diagnosis
//! instead of destroying the only evidence.

use std::fs;
use std::path::{Path, PathBuf};

use crate::errors::{AppError, Result};

use super::constants::UPDATE_RESULT_FILENAME;
use super::types::UpdateApplyOutcome;

/// Atomically record the apply outcome at an explicit result-file path.
pub fn write_update_result_to_path(
    result_file: &Path,
    outcome: &UpdateApplyOutcome,
) -> Result<PathBuf> {
    if let Some(parent) = result_file.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| AppError::Internal(format!("Cannot create result dir: {}", e)))?;
    }
    let mut map = serde_json::Map::new();
    map.insert(
        "status".to_string(),
        serde_json::Value::String(outcome.status.clone()),
    );
    map.insert(
        "version".to_string(),
        serde_json::Value::String(outcome.version.clone()),
    );
    map.insert(
        "target".to_string(),
        serde_json::Value::String(outcome.target.to_string_lossy().into_owned()),
    );
    map.insert(
        "backup".to_string(),
        outcome
            .backup
            .as_ref()
            .map(|p| serde_json::Value::String(p.to_string_lossy().into_owned()))
            .unwrap_or(serde_json::Value::Null),
    );
    if !outcome.message.is_empty() {
        map.insert(
            "message".to_string(),
            serde_json::Value::String(outcome.message.clone()),
        );
    }
    map.insert(
        "rolled_back".to_string(),
        serde_json::Value::Bool(outcome.rolled_back),
    );
    let text = serde_json::Value::Object(map).to_string();
    let tmp = result_file.with_extension("json.tmp");
    fs::write(&tmp, text)
        .map_err(|e| AppError::Internal(format!("Cannot write update result: {}", e)))?;
    fs::rename(&tmp, result_file)
        .map_err(|e| AppError::Internal(format!("Cannot write update result: {}", e)))?;
    Ok(result_file.to_path_buf())
}

/// Atomically record the apply outcome next to the staging root.
pub fn write_update_result(staging_root: &Path, outcome: &UpdateApplyOutcome) -> Result<PathBuf> {
    fs::create_dir_all(staging_root)
        .map_err(|e| AppError::Internal(format!("Cannot create staging dir: {}", e)))?;
    write_update_result_to_path(&staging_root.join(UPDATE_RESULT_FILENAME), outcome)
}

/// Read and consume (delete) a pending result file. Returns `None` when
/// absent; foreign statuses raise instead of being silently dropped.
/// The file is removed only after it parses: a corrupt file is kept for
/// diagnosis instead of destroying the only evidence.
pub fn consume_update_result(staging_root: &Path) -> Result<Option<UpdateApplyOutcome>> {
    let path = staging_root.join(UPDATE_RESULT_FILENAME);
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)
        .map_err(|e| AppError::Internal(format!("Cannot read update result: {}", e)))?;
    let doc: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| AppError::Internal(format!("Update result is not valid JSON: {}", e)))?;
    let status = doc
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if status != "applied" && status != "failed" {
        return Err(AppError::Internal(format!(
            "Unknown update result status: {:?}",
            status
        )));
    }
    let str_field = |key: &str| -> String {
        doc.get(key)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let outcome = UpdateApplyOutcome {
        status,
        version: str_field("version"),
        target: PathBuf::from(str_field("target")),
        backup: doc
            .get("backup")
            .and_then(|v| v.as_str())
            .map(PathBuf::from),
        message: str_field("message"),
        rolled_back: doc
            .get("rolled_back")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    };
    // Only a fully understood result is consumed.
    let _ = fs::remove_file(&path);
    Ok(Some(outcome))
}

/// Moves an unreadable result file aside so the next boot stays silent
/// while the evidence is preserved for diagnosis. Missing files are a
/// no-op; an older quarantine is replaced.
pub fn quarantine_update_result(staging_root: &Path) -> Result<PathBuf> {
    let path = staging_root.join(UPDATE_RESULT_FILENAME);
    let quarantined = staging_root.join(format!("{UPDATE_RESULT_FILENAME}.corrupt"));
    if path.exists() {
        if quarantined.exists() {
            fs::remove_file(&quarantined).map_err(AppError::from)?;
        }
        fs::rename(&path, &quarantined).map_err(AppError::from)?;
    }
    Ok(quarantined)
}
