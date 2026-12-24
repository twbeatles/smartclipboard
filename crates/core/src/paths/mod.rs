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
        let _ = std::fs::create_dir_all(&p);
        return p;
    }

    // 3. Fallback to current directory
    PathBuf::from(".")
}

pub fn resolve_db_path() -> PathBuf {
    // 0. Explicit override (tests, portable installs)
    if let Ok(override_path) = std::env::var("SMARTCLIPBOARD_DB_PATH") {
        return PathBuf::from(override_path);
    }
    // 1. Development fixture when present (never created, only reused)
    let dev_fixture = PathBuf::from("../../tests/native_parity/fixtures/synthetic_test_v6.db");
    if dev_fixture.exists() {
        return dev_fixture;
    }
    // 2. Canonical location
    let canonical = resolve_app_data_dir().join("clipboard_history_v6.db");
    if canonical.exists() {
        return canonical;
    }
    // 3. Backward compatibility: a database next to the working directory
    // (written by older builds) keeps being used instead of starting fresh.
    let adjacent = PathBuf::from("clipboard_history_v6.db");
    if adjacent.exists() {
        return adjacent;
    }
    canonical
}
