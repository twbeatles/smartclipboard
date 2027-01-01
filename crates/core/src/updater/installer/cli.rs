//! Detached `--apply-update` helper (Single Responsibility: helper CLI).
//!
//! Runs after the UI exits: waits for the parent to exit, applies with the
//! default `--smoke` check, relaunches the app, and records the result
//! file. Never touches the running UI process.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use crate::errors::{AppError, Result};
use crate::paths::{data_dir_override, DATA_DIR_FLAG};

use super::apply::{apply_staged_update, recover_interrupted_replace};
use super::constants::APPLY_WAIT_TIMEOUT;
use super::env::strip_bootloader_env;
use super::result::write_update_result_to_path;
use super::types::{ApplyRequest, ApplyUpdateArgs, UpdateApplyOutcome};

/// Copy the running executable to a helper path and spawn it detached with
/// the apply arguments, so the update can proceed after this process exits.
pub fn launch_update_helper(
    current_exe: &Path,
    helper_path: &Path,
    update_args: &[String],
) -> Result<()> {
    if helper_path.exists() {
        let _ = fs::remove_file(helper_path);
    }
    fs::copy(current_exe, helper_path)
        .map_err(|e| AppError::Internal(format!("Cannot stage update helper: {}", e)))?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let mut cmd = Command::new(helper_path);
        cmd.args(update_args);
        cmd.creation_flags(CREATE_NO_WINDOW);
        strip_bootloader_env(&mut cmd);
        cmd.spawn()
            .map_err(|e| AppError::Internal(format!("Cannot launch update helper: {}", e)))?;
    }
    #[cfg(not(windows))]
    {
        let mut cmd = Command::new(helper_path);
        cmd.args(update_args);
        strip_bootloader_env(&mut cmd);
        cmd.spawn()
            .map_err(|e| AppError::Internal(format!("Cannot launch update helper: {}", e)))?;
    }
    Ok(())
}

/// Standard key locations for the release-signing public key.
pub fn default_public_key_b64() -> Option<String> {
    std::env::var("SMARTCLIPBOARD_UPDATE_PUBLIC_KEY_B64")
        .ok()
        .filter(|v| !v.trim().is_empty())
}

fn take_flag_value(argv: &[String], flag: &str) -> Result<String> {
    argv.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| AppError::Internal(format!("Missing required flag {}", flag)))
}

/// Parse `--apply-update` helper arguments (program name already stripped).
pub fn parse_apply_update_args(argv: &[String]) -> Result<ApplyUpdateArgs> {
    let parent_pid: u32 = take_flag_value(argv, "--update-parent-pid")?
        .parse()
        .map_err(|_| AppError::Internal("Invalid --update-parent-pid".to_string()))?;
    let expected_size: u64 = take_flag_value(argv, "--update-expected-size")?
        .parse()
        .map_err(|_| AppError::Internal("Invalid --update-expected-size".to_string()))?;
    Ok(ApplyUpdateArgs {
        target: PathBuf::from(take_flag_value(argv, "--update-target")?),
        staged: PathBuf::from(take_flag_value(argv, "--update-staged")?),
        backup: PathBuf::from(take_flag_value(argv, "--update-backup")?),
        parent_pid,
        expected_sha256: take_flag_value(argv, "--update-expected-sha256")?,
        expected_size,
        result_file: PathBuf::from(take_flag_value(argv, "--update-result-file")?),
    })
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn WaitForSingleObject(handle: isize, milliseconds: u32) -> u32;
    fn CloseHandle(handle: isize) -> i32;
}

/// Waits until the process is gone. `false` when it outlives the timeout.
#[cfg(windows)]
fn wait_for_exit(pid: u32, timeout: Duration) -> bool {
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const WAIT_OBJECT_0: u32 = 0;
    unsafe {
        let handle = OpenProcess(SYNCHRONIZE, 0, pid);
        if handle == 0 {
            return true;
        }
        let result = WaitForSingleObject(handle, timeout.as_millis() as u32);
        CloseHandle(handle);
        result == WAIT_OBJECT_0
    }
}

#[cfg(not(windows))]
fn wait_for_exit(_pid: u32, _timeout: Duration) -> bool {
    true
}

/// Starts the installed app again after an update attempt, successful or not.
/// Waits for the old process first: a running executable can be replaced, and
/// a second instance would only hand over to the old one and exit.
pub fn relaunch_after_update(argv: &[String]) {
    let Ok(args) = parse_apply_update_args(argv) else {
        return;
    };
    if !args.target.is_file() || !wait_for_exit(args.parent_pid, APPLY_WAIT_TIMEOUT) {
        return;
    }
    let mut cmd = relaunch_command(&args.target, argv);
    if let Err(e) = cmd.spawn() {
        eprintln!("update helper: cannot restart the app: {}", e);
    }
}

/// Starts `target` with the data folder the updated app was running with.
pub fn relaunch_command(target: &Path, argv: &[String]) -> Command {
    let mut cmd = Command::new(target);
    if let Some(data_dir) = data_dir_override(argv) {
        cmd.arg(DATA_DIR_FLAG).arg(data_dir);
    }
    strip_bootloader_env(&mut cmd);
    cmd
}

fn failed_outcome(
    args: &ApplyUpdateArgs,
    message: String,
    rolled_back: bool,
) -> UpdateApplyOutcome {
    UpdateApplyOutcome {
        status: "failed".to_string(),
        version: String::new(),
        target: args.target.clone(),
        backup: if rolled_back {
            Some(args.backup.clone())
        } else {
            None
        },
        message,
        rolled_back,
    }
}

/// Helper entry point: wait for the parent to exit (observed as the target
/// becoming replaceable), apply with the default `--smoke` check, and
/// record the result file. Never touches the running UI process.
pub fn run_apply_update_cli(argv: &[String]) -> i32 {
    let args = match parse_apply_update_args(argv) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("update helper: {}", e);
            return 2;
        }
    };
    if args.parent_pid == 0 {
        eprintln!("update helper: parent pid must be positive");
        return 2;
    }
    // Stale backups are overwritten by `apply_staged_update`, and an
    // interrupted two-rename replacement is recovered there, so a leftover
    // backup must not fail the retry outright.
    // Recover a half-finished replacement before the first apply attempt:
    // without this the missing `target` would fail validation instead of
    // being restored from `backup`.
    recover_interrupted_replace(&args.target, &args.backup);
    let req = ApplyRequest {
        target: args.target.clone(),
        staged: args.staged.clone(),
        backup: args.backup.clone(),
        expected_sha256: args.expected_sha256.clone(),
        expected_size: args.expected_size,
        version: String::new(),
        smoke_check: None,
    };
    let deadline = Instant::now() + APPLY_WAIT_TIMEOUT;
    loop {
        match apply_staged_update(&req) {
            Ok(outcome) if outcome.status == "applied" => {
                let _ = write_update_result_to_path(&args.result_file, &outcome);
                return 0;
            }
            Ok(outcome)
                if (outcome
                    .message
                    .contains("Could not move current executable")
                    || outcome
                        .message
                        .contains("Could not replace target executable")
                    || outcome.message.contains("Could not clear stale backup"))
                    && Instant::now() < deadline =>
            {
                // Target still held (parent/al scanner): the failed first
                // move leaves the install intact, so retry until it becomes
                // movable or we time out.
                std::thread::sleep(Duration::from_millis(300));
                continue;
            }
            Ok(outcome) => {
                let _ = write_update_result_to_path(&args.result_file, &outcome);
                eprintln!("update helper: {}", outcome.message);
                return 1;
            }
            Err(e) => {
                let outcome = failed_outcome(&args, e.to_string(), false);
                let _ = write_update_result_to_path(&args.result_file, &outcome);
                eprintln!("update helper: {}", outcome.message);
                return 1;
            }
        }
    }
}
