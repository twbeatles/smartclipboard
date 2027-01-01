//! Artifact staging (Single Responsibility: verified download to disk).
//!
//! Streams the manifest artifact into the staging directory while
//! enforcing the exact expected byte count and sha256. Partial files are
//! removed on failure.

use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::errors::{AppError, Result};
use crate::updater::manifest::{fetch_https, ReleaseManifest};

use super::constants::ARTIFACT_CHUNK_BYTES;
use super::hash::hex_encode;
use super::types::StagedArtifact;

/// Stream `reader` into the staging directory while enforcing the exact
/// expected byte count and sha256. Partial files are removed on failure.
pub fn stage_artifact<R: Read>(
    manifest: &ReleaseManifest,
    reader: R,
    staging_root: &Path,
) -> Result<StagedArtifact> {
    fs::create_dir_all(staging_root)
        .map_err(|e| AppError::Internal(format!("Cannot create staging dir: {}", e)))?;
    let staged_path = staging_root.join(format!(
        "SmartClipboard-Update-v{}.exe.download",
        manifest.version
    ));
    let _ = fs::remove_file(&staged_path);

    let mut reader = reader.take(manifest.artifact_size + 1);
    let mut file = fs::File::create(&staged_path)
        .map_err(|e| AppError::Internal(format!("Cannot stage artifact: {}", e)))?;
    let mut hasher = Sha256::new();
    let mut total: u64 = 0;
    let mut chunk = vec![0u8; ARTIFACT_CHUNK_BYTES];
    loop {
        let read = reader
            .read(&mut chunk)
            .map_err(|e| AppError::Internal(format!("Artifact download failed: {}", e)))?;
        if read == 0 {
            break;
        }
        total += read as u64;
        if total > manifest.artifact_size {
            drop(file);
            let _ = fs::remove_file(&staged_path);
            return Err(AppError::Internal(format!(
                "Artifact exceeds expected size of {} bytes",
                manifest.artifact_size
            )));
        }
        hasher.update(&chunk[..read]);
        file.write_all(&chunk[..read])
            .map_err(|e| AppError::Internal(format!("Cannot stage artifact: {}", e)))?;
    }
    if total != manifest.artifact_size {
        drop(file);
        let _ = fs::remove_file(&staged_path);
        return Err(AppError::Internal(format!(
            "Artifact size mismatch: got {} bytes, expected {} bytes",
            total, manifest.artifact_size
        )));
    }
    let digest = hex_encode(&hasher.finalize());
    if digest != manifest.artifact_sha256 {
        drop(file);
        let _ = fs::remove_file(&staged_path);
        return Err(AppError::Internal(
            "Artifact sha256 mismatch; refusing staged file".to_string(),
        ));
    }
    file.sync_all()
        .map_err(|e| AppError::Internal(format!("Cannot stage artifact: {}", e)))?;
    drop(file);
    Ok(StagedArtifact {
        path: staged_path,
        manifest: manifest.clone(),
    })
}

/// Download the verified manifest artifact over https-only (redirects
/// re-validated) and stage it with exact size + sha256 enforcement.
pub fn download_artifact_to_stage(
    manifest: &ReleaseManifest,
    staging_root: &Path,
) -> Result<StagedArtifact> {
    let response = fetch_https(
        &manifest.artifact_url,
        "application/octet-stream",
        "Artifact",
    )?;
    stage_artifact(manifest, response.into_body().into_reader(), staging_root)
}
