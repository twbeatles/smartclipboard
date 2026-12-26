//! Blocking update workflow shared by every UI: check the signed feed,
//! download + stage the artifact, then hand off to a detached helper copy
//! that applies the update after this process exits. The pending result is
//! consumed at the next startup.

use std::fs;
use std::path::PathBuf;

use serde::Serialize;

use super::{
    check_for_updates, consume_update_result, default_manifest_url, download_artifact_to_stage,
    launch_update_helper, quarantine_update_result, resolve_public_key_b64,
    resolve_update_staging_root, UpdateApplyOutcome, UpdateCheck, UPDATE_RESULT_FILENAME,
};
use crate::errors::{AppError, Result};
use crate::paths::{data_dir_override, DATA_DIR_FLAG};

fn current_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

fn resolve_key() -> Result<String> {
    resolve_public_key_b64()
        .ok_or_else(|| AppError::Internal("No update signing key available".to_string()))
}

fn install_dir() -> Result<PathBuf> {
    let exe = std::env::current_exe()
        .map_err(|e| AppError::Internal(format!("Cannot locate current executable: {}", e)))?;
    exe.parent()
        .map(|p| p.to_path_buf())
        .ok_or_else(|| AppError::Internal("Current executable has no parent directory".to_string()))
}

fn dev_guard() -> Result<()> {
    if cfg!(debug_assertions) {
        return Err(AppError::Internal(
            "Self-update is only available in release builds".to_string(),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateCheckDto {
    pub status: String,
    pub current_version: String,
    pub version: Option<String>,
    pub artifact_url: Option<String>,
    pub artifact_size: Option<u64>,
    pub expires_at: Option<String>,
}

impl UpdateCheckDto {
    fn from_check(check: UpdateCheck, current_version: String) -> Self {
        match check {
            UpdateCheck::Available(manifest) => Self {
                status: "available".to_string(),
                current_version,
                version: Some(manifest.version),
                artifact_url: Some(manifest.artifact_url),
                artifact_size: Some(manifest.artifact_size),
                expires_at: Some(manifest.expires_at),
            },
            UpdateCheck::NoUpdate => Self {
                status: "no_update".to_string(),
                current_version,
                version: None,
                artifact_url: None,
                artifact_size: None,
                expires_at: None,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateDownloadDto {
    pub version: String,
    pub staged_path: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateApplyDto {
    pub status: String,
    pub version: String,
}

/// Check the signed release feed. Never touches the running binary.
pub fn check() -> Result<UpdateCheckDto> {
    let current = current_version();
    let result = check_for_updates(&default_manifest_url(), &resolve_key()?, Some(&current))?;
    Ok(UpdateCheckDto::from_check(result, current))
}

/// Download and stage the verified artifact. Refused in dev builds.
pub fn download() -> Result<UpdateDownloadDto> {
    dev_guard()?;
    let url = default_manifest_url();
    let key = resolve_key()?;
    let current = current_version();
    let dir = install_dir()?;
    let manifest = match check_for_updates(&url, &key, Some(&current))? {
        UpdateCheck::Available(manifest) => manifest,
        UpdateCheck::NoUpdate => {
            return Err(AppError::Internal(
                "No verified update available".to_string(),
            ))
        }
    };
    let staging_root = resolve_update_staging_root(&dir);
    let staged = download_artifact_to_stage(&manifest, &staging_root)?;
    Ok(UpdateDownloadDto {
        version: manifest.version,
        staged_path: staged.path.to_string_lossy().into_owned(),
    })
}

/// Hand a staged artifact to the detached helper; the caller must then exit.
/// The helper re-validates, applies, smoke-checks and records the result file
/// for the next startup.
pub fn apply(staged_path: &str) -> Result<UpdateApplyDto> {
    dev_guard()?;
    let url = default_manifest_url();
    let key = resolve_key()?;
    let current = current_version();
    let dir = install_dir()?;
    let manifest = match check_for_updates(&url, &key, Some(&current))? {
        UpdateCheck::Available(manifest) => manifest,
        UpdateCheck::NoUpdate => {
            return Err(AppError::Internal(
                "No verified update available".to_string(),
            ))
        }
    };
    let staged = PathBuf::from(staged_path);
    if !staged.is_file() {
        return Err(AppError::Internal(
            "Staged update file is missing".to_string(),
        ));
    }
    let exe = std::env::current_exe()
        .map_err(|e| AppError::Internal(format!("Cannot locate current executable: {}", e)))?;
    let exe_name = exe
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| AppError::Internal("Invalid executable name".to_string()))?;
    // Same-directory .exe copy: satisfies the apply path policy, and the
    // helper re-verifies size + sha256 against the fresh manifest.
    let dest = dir.join(format!("SmartClipboard-Update-v{}.exe", manifest.version));
    fs::copy(&staged, &dest)
        .map_err(|e| AppError::Internal(format!("Cannot prepare staged update: {}", e)))?;
    let backup = dir.join(format!(
        "{}.v{}.{}.bak",
        exe_name,
        manifest.version,
        std::process::id()
    ));
    let staging_root = resolve_update_staging_root(&dir);
    fs::create_dir_all(&staging_root)
        .map_err(|e| AppError::Internal(format!("Cannot create staging dir: {}", e)))?;
    let helper = staging_root.join(format!("update-helper-{}.exe", std::process::id()));
    let result_file = staging_root.join(UPDATE_RESULT_FILENAME);
    let mut args = vec![
        "--apply-update".to_string(),
        "--update-target".to_string(),
        exe.to_string_lossy().into_owned(),
        "--update-staged".to_string(),
        dest.to_string_lossy().into_owned(),
        "--update-backup".to_string(),
        backup.to_string_lossy().into_owned(),
        "--update-parent-pid".to_string(),
        std::process::id().to_string(),
        "--update-expected-sha256".to_string(),
        manifest.artifact_sha256.clone(),
        "--update-expected-size".to_string(),
        manifest.artifact_size.to_string(),
        "--update-result-file".to_string(),
        result_file.to_string_lossy().into_owned(),
    ];
    // The helper starts the updated app with the same data folder.
    let argv: Vec<String> = std::env::args().collect();
    if let Some(data_dir) = data_dir_override(&argv) {
        let data_dir = std::path::absolute(&data_dir).unwrap_or(data_dir);
        args.push(DATA_DIR_FLAG.to_string());
        args.push(data_dir.to_string_lossy().into_owned());
    }
    launch_update_helper(&exe, &helper, &args)?;
    Ok(UpdateApplyDto {
        status: "helper_launched".to_string(),
        version: manifest.version,
    })
}

/// Read and consume the helper's result file from the previous run.
pub fn pending_result() -> Result<Option<UpdateApplyOutcome>> {
    consume_update_result(&resolve_update_staging_root(&install_dir()?))
}

/// Move an unreadable result file aside after it was surfaced once, so
/// later boots stay silent while the evidence is preserved.
pub fn quarantine_pending_result() -> Result<PathBuf> {
    quarantine_update_result(&resolve_update_staging_root(&install_dir()?))
}

/// Maps a consumed update result to the startup notice. A corrupt or
/// unknown result is kept on disk for diagnosis, so it must still surface
/// once instead of vanishing into a warning log.
pub fn update_notice_for(
    result: &Result<Option<UpdateApplyOutcome>>,
    current_version: &str,
) -> Option<String> {
    match result {
        Ok(outcome) => {
            let outcome = outcome.as_ref()?;
            if outcome.status == "applied" {
                return Some(format!("v{} 버전으로 업데이트했습니다.", current_version));
            }
            let mut notice = "업데이트를 설치하지 못했습니다.".to_string();
            if outcome.rolled_back {
                notice.push_str(" 이전 버전으로 되돌렸습니다.");
            }
            Some(notice)
        }
        Err(_) => Some("업데이트 결과를 확인하지 못했습니다.".to_string()),
    }
}
