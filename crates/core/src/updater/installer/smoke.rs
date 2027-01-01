//! Post-replace smoke check (Single Responsibility: `target --smoke`).

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use super::constants::SMOKE_TIMEOUT;
use super::env::strip_bootloader_env;

/// Smoke-check override for [`super::types::ApplyRequest`] (tests inject
/// fakes here).
pub type SmokeCheck = super::types::SmokeCheck;

/// Default smoke check: run `target --smoke` with a timeout.
pub fn default_smoke_check(target: &Path) -> bool {
    let mut cmd = Command::new(target);
    cmd.arg("--smoke");
    strip_bootloader_env(&mut cmd);
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(_) => return false,
    };
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {}
            Err(_) => return false,
        }
        if start.elapsed() > SMOKE_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}
