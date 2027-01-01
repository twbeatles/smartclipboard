//! Updater tunables (Single Responsibility: sizes, timeouts, file names).

use std::time::Duration;

pub const ARTIFACT_CHUNK_BYTES: usize = 1024 * 1024;
pub const SMOKE_TIMEOUT: Duration = Duration::from_secs(60);
pub const UPDATE_RESULT_FILENAME: &str = "last-update-result.json";
pub const UPDATE_STAGING_DIRNAME: &str = ".updates";
pub const BACKUP_KEEP_COUNT: usize = 2;
/// How long the `--apply-update` helper waits for the parent process to
/// exit (via replace retries) before giving up.
pub const APPLY_WAIT_TIMEOUT: Duration = Duration::from_secs(60);
