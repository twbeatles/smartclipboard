//! Startup state construction (Single Responsibility: open + restore).

use std::path::Path;
use std::sync::atomic::Ordering;

use crate::app_state::AppState;
use crate::database::Database;
use crate::errors::Result;

use super::settings::{PAUSED_SETTING, PRIVACY_SETTING};

/// Opens the database, restores persisted capture flags and purges expired
/// trash.
pub fn open_app_state(db_path: &Path) -> Result<AppState> {
    let (db, db_readonly) = match Database::open_read_write(db_path) {
        Ok(db) => (db, false),
        Err(e) => {
            // Never pretend a degraded database is healthy: the fallback is
            // flagged so the shell can warn and stop capturing.
            tracing::error!(
                "Read-write database open failed, falling back to read-only: {:?}",
                e
            );
            (Database::open_read_only(db_path)?, true)
        }
    };
    let mut state = AppState::new(db);
    state.db_readonly = db_readonly;
    let flag = |key: &str| state.db.get_setting(key).ok().flatten().as_deref() == Some("1");
    state
        .privacy_mode
        .store(flag(PRIVACY_SETTING), Ordering::SeqCst);
    state
        .monitoring_paused
        .store(flag(PAUSED_SETTING), Ordering::SeqCst);
    match state.db.purge_expired_trash() {
        Ok(0) => {}
        Ok(n) => tracing::info!("Purged {} expired trash rows", n),
        Err(e) => tracing::warn!("Failed to purge expired trash: {:?}", e),
    }
    match state.db.enforce_history_limit() {
        Ok(0) => {}
        Ok(n) => tracing::info!("Enforced history limit, removed {} rows", n),
        Err(e) => tracing::warn!("Failed to enforce history limit: {:?}", e),
    }
    match state.db.enforce_image_limit() {
        Ok(0) => {}
        Ok(n) => tracing::info!("Enforced image limit, removed {} rows", n),
        Err(e) => tracing::warn!("Failed to enforce image limit: {:?}", e),
    }
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_database_surfaces_an_error_instead_of_panicking() {
        let dir = std::env::temp_dir().join(format!("sc-broken-db-{}", std::process::id()));
        std::fs::create_dir_all(&dir).ok();
        // A directory is not a database: read-write and read-only opens
        // both fail, so the caller (main) gets an Err to report and exit
        // with instead of an `expect` panic.
        assert!(open_app_state(&dir).is_err());
        std::fs::remove_dir(&dir).ok();
    }
}
