//! Updater data shapes (Single Responsibility: staging/apply arguments).
//!
//! Kept in one place so `stage`, `apply`, `result` and `cli` share them
//! without module cycles (Dependency Inversion: depend on these, not on
//! each other).

use std::path::{Path, PathBuf};

use crate::updater::manifest::ReleaseManifest;

/// Handle for a downloaded artifact waiting in the staging directory.
#[derive(Debug, Clone)]
pub struct StagedArtifact {
    pub path: PathBuf,
    pub manifest: ReleaseManifest,
}

/// Final outcome of an apply attempt, mirrored to the result file.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct UpdateApplyOutcome {
    pub status: String,
    pub version: String,
    pub target: PathBuf,
    pub backup: Option<PathBuf>,
    pub message: String,
    pub rolled_back: bool,
}

/// Smoke-check override for [`super::apply::ApplyRequest`] (tests inject
/// fakes here).
pub type SmokeCheck = Box<dyn Fn(&Path) -> bool + Send>;

#[allow(clippy::too_many_arguments)]
pub struct ApplyRequest {
    pub target: PathBuf,
    pub staged: PathBuf,
    pub backup: PathBuf,
    pub expected_sha256: String,
    pub expected_size: u64,
    pub version: String,
    /// Smoke check override (tests inject fakes here).
    pub smoke_check: Option<SmokeCheck>,
}

/// Arguments for the detached `--apply-update` helper mode, mirroring the
/// flags the Python `launch_update_helper` spawns (single-dash `--update-*`
/// long names).
#[derive(Debug, Clone)]
pub struct ApplyUpdateArgs {
    pub target: PathBuf,
    pub staged: PathBuf,
    pub backup: PathBuf,
    pub parent_pid: u32,
    pub expected_sha256: String,
    pub expected_size: u64,
    pub result_file: PathBuf,
}
