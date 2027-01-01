//! Pre-import database backup (Single Responsibility: safety copy).
//!
//! A failed backup never blocks the import; the transaction still guards it.

use crate::database::Database;
use crate::errors::AppError;

/// Best-effort copy of the database file before a destructive import.
/// A failed backup never blocks the import; the transaction still guards it.
/// The WAL is checkpointed first so the file copy is self-consistent, and
/// the `-wal`/`-shm` sidecars are copied alongside the main file.
pub(crate) fn backup_before_import(db: &Database) {
    let src = db.path();
    if !src.is_file() {
        return;
    }
    // Checkpoint so the main file holds every committed transaction.
    // A stale error here only makes the backup older, never blocks import.
    let _ = db.with_conn(|conn| {
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok::<(), AppError>(())
    });
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let dst = src.with_extension(format!("pre-import-{}.bak", stamp));
    match std::fs::copy(src, &dst) {
        Ok(_) => tracing::info!("Pre-import backup written to {:?}", dst),
        Err(e) => tracing::warn!("Pre-import backup failed (continuing): {}", e),
    }
    for sidecar in ["wal", "shm"] {
        let src_side = src.with_extension(sidecar);
        if src_side.is_file() {
            let dst_side = std::path::PathBuf::from(format!("{}.{}", dst.display(), sidecar));
            if let Err(e) = std::fs::copy(&src_side, &dst_side) {
                tracing::warn!(
                    "Pre-import backup sidecar {:?} copy failed (continuing): {}",
                    src_side,
                    e
                );
            }
        }
    }
}
