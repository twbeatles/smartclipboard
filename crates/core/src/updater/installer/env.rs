//! Child-process environment hygiene (Single Responsibility: bootloader
//! variable stripping).
//!
//! Parity with the Python `sanitized_update_env`: a helper or `--smoke`
//! child that inherits a stale `_MEIPASS` probes a deleted temp dir.

use std::process::Command;

/// Bootloader env vars that must not leak into update child processes.
/// (Parity with the Python `sanitized_update_env`: a helper or `--smoke`
/// child that inherits a stale `_MEIPASS` probes a deleted temp dir.)
pub fn is_bootloader_env_key(key: &str) -> bool {
    key.starts_with("_MEI") || key.starts_with("_PYI")
}

/// Strip bootloader variables from a child [`Command`].
pub fn strip_bootloader_env(cmd: &mut Command) {
    let stale: Vec<String> = std::env::vars()
        .map(|(k, _)| k)
        .filter(|k| is_bootloader_env_key(k))
        .collect();
    for key in stale {
        cmd.env_remove(key);
    }
}
