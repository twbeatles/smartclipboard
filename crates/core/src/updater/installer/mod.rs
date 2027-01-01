//! Staged download, atomic apply with backup/rollback, and result-file
//! protocol for the native updater (G-3).
//!
//! Ports `legacy/python/smartclipboard_core/update_installer.py`: exact
//! size + sha256 staging verification, same-directory backup, smoke check,
//! cleanup of older backups (keep 2), atomic result recording and the
//! detached helper handshake used to replace a running executable.
//!
//! Split by responsibility (SOLID/SRP): `constants` owns tunables,
//! `types` owns shared shapes, `hash` verifies bytes, `env` scrubs child
//! environments, `smoke` runs `--smoke`, `stage` downloads, `apply`
//! replaces, `result` records, `cli` runs the detached helper.
//! Re-exported here so `crate::updater::{...}` keeps working unchanged.

mod apply;
mod cli;
mod constants;
mod env;
mod hash;
mod result;
mod smoke;
mod stage;
mod types;

pub use apply::{
    apply_staged_update, cleanup_old_backups, recover_interrupted_replace,
    resolve_update_staging_root,
};
pub use cli::{
    default_public_key_b64, launch_update_helper, parse_apply_update_args, relaunch_after_update,
    relaunch_command, run_apply_update_cli,
};
pub use constants::{
    APPLY_WAIT_TIMEOUT, ARTIFACT_CHUNK_BYTES, BACKUP_KEEP_COUNT, SMOKE_TIMEOUT,
    UPDATE_RESULT_FILENAME, UPDATE_STAGING_DIRNAME,
};
pub use env::{is_bootloader_env_key, strip_bootloader_env};
pub use result::{
    consume_update_result, quarantine_update_result, write_update_result,
    write_update_result_to_path,
};
pub use smoke::{default_smoke_check, SmokeCheck};
pub use stage::{download_artifact_to_stage, stage_artifact};
pub use types::{ApplyRequest, ApplyUpdateArgs, StagedArtifact, UpdateApplyOutcome};
