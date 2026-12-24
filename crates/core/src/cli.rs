//! Command-line modes that must finish before any UI boots.

use crate::updater::{relaunch_after_update, resolve_public_key_b64, run_apply_update_cli};

/// Minimal smoke check for the updater: no GUI, no DB, exit fast.
/// Mirrors the Python `--smoke` contract (version + signing key present).
fn run_smoke_check() -> i32 {
    let version = env!("CARGO_PKG_VERSION");
    if version.is_empty() {
        eprintln!("smoke: missing version");
        return 1;
    }
    if resolve_public_key_b64().is_none() {
        eprintln!("smoke: missing update signing key");
        return 1;
    }
    println!("smartclipboard {} smoke ok", version);
    0
}

/// Runs `--smoke` / `--apply-update` and returns the exit code, or `None`
/// when the app should start normally.
pub fn run_helper_mode(argv: &[String]) -> Option<i32> {
    if argv.iter().any(|a| a == "--smoke") {
        return Some(run_smoke_check());
    }
    if argv.iter().any(|a| a == "--apply-update") {
        let rest: Vec<String> = argv
            .iter()
            .skip(1)
            .filter(|a| *a != "--apply-update")
            .cloned()
            .collect();
        let code = run_apply_update_cli(&rest);
        relaunch_after_update(&rest);
        return Some(code);
    }
    None
}
