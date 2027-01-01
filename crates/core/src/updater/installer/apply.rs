//! Atomic apply with backup/rollback (Single Responsibility: replace).
//!
//! Validates paths and hashes, moves the install aside with a rename
//! (Windows cannot overwrite or delete a running exe, but it can rename
//! it), moves the staged file into place, smoke-checks, rolls back on any
//! failure. A stale backup from a previous attempt is overwritten instead
//! of refusing with "already exists", which used to wedge every later retry.

use std::fs;
use std::path::{Path, PathBuf};

use crate::errors::Result;

use super::constants::BACKUP_KEEP_COUNT;
use super::hash::verify_file_sha256;
use super::smoke::default_smoke_check;
use super::types::{ApplyRequest, UpdateApplyOutcome};

fn looks_like_exe(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("exe"))
        .unwrap_or(false)
}

/// Recover a replacement interrupted between the two renames: the previous
/// run moved `target` to `backup` but never moved the staged file into
/// place, so `target` is missing. Rename the backup back before validating.
pub fn recover_interrupted_replace(target: &Path, backup: &Path) {
    if !target.exists() && backup.is_file() {
        let _ = fs::rename(backup, target);
    }
}

/// Atomically replace `target` with the staged file: validate paths and
/// hashes, move the install aside with a rename (Windows cannot overwrite
/// or delete a running exe, but it can rename it), move the staged file
/// into place, smoke-check, roll back on any failure. A stale backup from
/// a previous attempt is overwritten instead of refusing with
/// "already exists", which used to wedge every later retry.
pub fn apply_staged_update(req: &ApplyRequest) -> Result<UpdateApplyOutcome> {
    let fail = |message: String, rolled_back: bool| UpdateApplyOutcome {
        status: "failed".to_string(),
        version: req.version.clone(),
        target: req.target.clone(),
        backup: None,
        message,
        rolled_back,
    };

    recover_interrupted_replace(&req.target, &req.backup);

    if !looks_like_exe(&req.target) || !looks_like_exe(&req.staged) {
        return Ok(fail(
            "Target and staged files must both be .exe files".to_string(),
            false,
        ));
    }
    if req.target == req.staged || req.target == req.backup || req.staged == req.backup {
        return Ok(fail(
            "Target, staged and backup paths must all differ".to_string(),
            false,
        ));
    }
    let target_parent = req.target.parent();
    if target_parent != req.staged.parent() || target_parent != req.backup.parent() {
        return Ok(fail(
            "Target, staged and backup must live in the same directory".to_string(),
            false,
        ));
    }

    let staged_meta = match fs::metadata(&req.staged) {
        Ok(m) => m,
        Err(_) => {
            return Ok(fail("Staged file is missing".to_string(), false));
        }
    };
    if staged_meta.len() != req.expected_size {
        return Ok(fail(
            "Staged file size does not match manifest".to_string(),
            false,
        ));
    }
    if !verify_file_sha256(&req.staged, &req.expected_sha256)? {
        return Ok(fail(
            "Staged file sha256 does not match manifest".to_string(),
            false,
        ));
    }

    // Discard a stale backup left by a previous attempt instead of refusing.
    if req.backup.exists() {
        let _ = fs::remove_file(&req.backup);
    }
    if req.backup.exists() {
        return Ok(fail("Could not clear stale backup".to_string(), false));
    }

    // First move: the install aside. When this fails the install is still
    // intact at `target`.
    if fs::rename(&req.target, &req.backup).is_err() {
        return Ok(fail(
            "Could not move current executable to backup".to_string(),
            false,
        ));
    }
    if fs::rename(&req.staged, &req.target).is_err() {
        let restored = fs::rename(&req.backup, &req.target).is_ok();
        return Ok(fail(
            if restored {
                "Could not replace target executable; previous version restored".to_string()
            } else {
                "Could not replace target executable AND rollback failed; backup may remain"
                    .to_string()
            },
            restored,
        ));
    }

    let smoke_ok = match &req.smoke_check {
        Some(check) => check(&req.target),
        None => default_smoke_check(&req.target),
    };
    if !smoke_ok {
        // Roll back: `rename` overwrites `target` on Windows, so no prior
        // delete (which would hit WinError 5 on a held file).
        let restored = fs::rename(&req.backup, &req.target).is_ok();
        return Ok(UpdateApplyOutcome {
            status: "failed".to_string(),
            version: req.version.clone(),
            target: req.target.clone(),
            backup: None,
            message: if restored {
                "Smoke check failed; previous version restored".to_string()
            } else {
                "Smoke check failed AND rollback failed; backup may remain".to_string()
            },
            rolled_back: restored,
        });
    }

    cleanup_old_backups(&req.target, BACKUP_KEEP_COUNT);
    Ok(UpdateApplyOutcome {
        status: "applied".to_string(),
        version: req.version.clone(),
        target: req.target.clone(),
        backup: Some(req.backup.clone()),
        message: String::new(),
        rolled_back: false,
    })
}

/// Keep the newest `keep` `<target>.v*.bak` files, delete the rest.
pub fn cleanup_old_backups(target: &Path, keep: usize) {
    let parent = match target.parent() {
        Some(p) => p,
        None => return,
    };
    let stem = match target.file_name().and_then(|n| n.to_str()) {
        Some(n) => n.to_string(),
        None => return,
    };
    let prefix = format!("{}.v", stem);
    let suffix = ".bak";
    let mut backups: Vec<(PathBuf, std::time::SystemTime)> = Vec::new();
    let entries = match fs::read_dir(parent) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(&prefix) && name.ends_with(suffix) {
            let modified = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            backups.push((entry.path(), modified));
        }
    }
    backups.sort_by_key(|b| std::cmp::Reverse(b.1));
    for (path, _) in backups.into_iter().skip(keep) {
        let _ = fs::remove_file(path);
    }
}

/// Staging root for downloads, backups bookkeeping and the result file:
/// `<install_dir>/.updates` (mirrors the Python `resolve_update_staging_root`).
pub fn resolve_update_staging_root(install_dir: &Path) -> PathBuf {
    install_dir.join(super::constants::UPDATE_STAGING_DIRNAME)
}
