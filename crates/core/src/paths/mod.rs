use std::path::PathBuf;

pub const DATA_DIR_FLAG: &str = "--data-dir";

/// The folder given with `--data-dir`, if any.
pub fn data_dir_override(argv: &[String]) -> Option<PathBuf> {
    let at = argv.iter().position(|arg| arg == DATA_DIR_FLAG)?;
    argv.get(at + 1).map(PathBuf::from)
}

/// Resolves application data directory following the migration plan priority:
/// 1. --data-dir command-line argument override
/// 2. %LOCALAPPDATA%\SmartClipboard
/// 3. Portable adjacent directory
pub fn resolve_app_data_dir() -> PathBuf {
    // 1. Command-line --data-dir override
    let argv: Vec<String> = std::env::args().collect();
    if let Some(p) = data_dir_override(&argv) {
        let _ = std::fs::create_dir_all(&p);
        return p;
    }

    // 2. %LOCALAPPDATA%\SmartClipboard
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        let p = PathBuf::from(local_app_data).join("SmartClipboard");
        if let Err(e) = std::fs::create_dir_all(&p) {
            tracing::warn!(
                "Could not create app data dir {:?}: {} (falling back to current directory)",
                p,
                e
            );
        } else {
            return p;
        }
    } else {
        tracing::warn!("LOCALAPPDATA is not set; falling back to current directory");
    }

    // 3. Fallback to current directory
    PathBuf::from(".")
}

pub fn resolve_db_path() -> PathBuf {
    // 0. Explicit override (tests, portable installs)
    if let Ok(override_path) = std::env::var("SMARTCLIPBOARD_DB_PATH") {
        let p = PathBuf::from(override_path);
        tracing::info!("Using database override: {:?}", p);
        return p;
    }
    // 1. Canonical location
    let canonical = resolve_app_data_dir().join("clipboard_history_v6.db");
    if canonical.exists() {
        tracing::info!("Using canonical database: {:?}", canonical);
        return canonical;
    }
    // 2. Backward compatibility: a database next to the working directory
    // (written by older builds) keeps being used instead of starting fresh.
    // This depends on the working directory, so the choice is logged.
    let adjacent = PathBuf::from("clipboard_history_v6.db");
    if adjacent.exists() {
        tracing::info!("Using adjacent database: {:?}", adjacent);
        return adjacent;
    }
    tracing::info!("Creating canonical database: {:?}", canonical);
    canonical
}
