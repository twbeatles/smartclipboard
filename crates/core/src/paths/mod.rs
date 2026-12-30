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

    // 3. Fallback to current directory. Probe writability now so a
    // read-only working directory (e.g. Program Files) fails with a clear
    // log line instead of a confusing database error later.
    let cwd = PathBuf::from(".");
    let probe = format!(".smartclipboard-write-probe-{}", std::process::id());
    let writable = std::fs::write(&probe, "probe")
        .map(|_| std::fs::remove_file(&probe).is_ok())
        .unwrap_or(false);
    if !writable {
        tracing::error!(
            "Current directory is not writable; startup will fail. \
             Use --data-dir <folder> to choose a writable location."
        );
    }
    cwd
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
    // This depends on the working directory, so the choice is a warning:
    // launching from another folder silently opens another database and
    // the history looks like it vanished.
    let adjacent = PathBuf::from("clipboard_history_v6.db");
    if adjacent.exists() {
        tracing::warn!(
            "Using adjacent database {:?} instead of the canonical one. \
             Move it next to {:?} or pass --data-dir <folder> to keep one database.",
            adjacent,
            canonical
        );
        return adjacent;
    }
    tracing::info!("Creating canonical database: {:?}", canonical);
    canonical
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_dir_override_parses_flag_and_value() {
        let argv = vec![
            "smartclipboard".to_string(),
            "--data-dir".to_string(),
            "D:\\data".to_string(),
        ];
        assert_eq!(data_dir_override(&argv), Some(PathBuf::from("D:\\data")));
        let missing_value = vec!["smartclipboard".to_string(), "--data-dir".to_string()];
        assert_eq!(data_dir_override(&missing_value), None);
        let absent = vec!["smartclipboard".to_string()];
        assert_eq!(data_dir_override(&absent), None);
    }

    #[test]
    fn db_path_env_override_wins_over_everything() {
        let dir = std::env::temp_dir().join(format!("sc-db-override-{}", std::process::id()));
        std::fs::create_dir_all(&dir).ok();
        let custom = dir.join("custom.db");
        std::env::set_var("SMARTCLIPBOARD_DB_PATH", &custom);
        assert_eq!(resolve_db_path(), custom);
        std::env::remove_var("SMARTCLIPBOARD_DB_PATH");
        std::fs::remove_dir_all(&dir).ok();
    }
}
