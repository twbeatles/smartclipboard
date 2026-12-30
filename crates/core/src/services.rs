//! Operations shared by every UI: each one combines the database, the
//! clipboard and the shared write guard, so shells never repeat that logic.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::action_palette::{action_effect, execute_action};
use crate::app_state::AppState;
use crate::app_state::ArmedClipboard;
use crate::clipboard::fetch_title::extract_first_url;
use crate::clipboard::win32::{
    get_sequence_number, read_clipboard_text, start_clipboard_listener, write_clipboard_text,
};
use crate::clipboard::ClipboardPipeline;
use crate::database::Database;
use crate::errors::{AppError, Result};
use crate::events::{AppEvent, EventSink};

const SECRET_CLEAR_DELAY: Duration = Duration::from_secs(30);
/// After the first delay, keep retrying while the clipboard stays locked.
const SECRET_CLEAR_RETRIES: u32 = 12;
const SECRET_CLEAR_RETRY_DELAY: Duration = Duration::from_secs(5);

fn secret_hash(text: &str) -> [u8; 32] {
    use sha2::Digest;
    let mut hasher = sha2::Sha256::new();
    hasher.update(text.as_bytes());
    hasher.finalize().into()
}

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

/// Starts background clipboard capture for the rest of the process lifetime.
/// The pipeline shares `AppState`'s guard with every internal write.
pub fn start_capture(state: &AppState, events: EventSink) {
    let pipeline =
        ClipboardPipeline::new(Arc::new(state.clone()), state.write_guard.clone(), events);
    let listener = start_clipboard_listener(move || pipeline.process_event());
    std::mem::forget(listener);
}

/// Settings that keep the capture state ("1" or "0") across restarts.
pub const PRIVACY_SETTING: &str = "privacy_mode";
pub const PAUSED_SETTING: &str = "monitoring_paused";

/// Takes effect at once; the caller stores [`PRIVACY_SETTING`].
pub fn set_privacy(state: &AppState, events: &EventSink, enabled: bool) {
    state.privacy_mode.store(enabled, Ordering::SeqCst);
    events(AppEvent::PrivacyChanged(enabled));
}

/// Takes effect at once; the caller stores [`PAUSED_SETTING`].
pub fn set_monitoring(state: &AppState, events: &EventSink, enabled: bool) {
    state.monitoring_paused.store(!enabled, Ordering::SeqCst);
    events(AppEvent::MonitoringChanged(enabled));
}

/// Runs a palette action on a history item. `replace` actions write the
/// result back to the same row (merge on duplicate) and to the clipboard;
/// `copy` actions (e.g. hashes) only write the clipboard so the source text
/// survives; `view` actions (statistics) only return the result. Never
/// re-triggers the automatic copy-rule pipeline.
pub fn run_palette_action(state: &AppState, item_id: i64, action_id: &str) -> Result<String> {
    let detail = state.db.get_history_detail(item_id)?;
    let output = execute_action(action_id, &detail.content)?;
    let effect = action_effect(action_id);
    if effect == "view" {
        return Ok(output);
    }
    // The clipboard can be held by another app, so write it first: an error
    // then always means that the item is unchanged.
    if !write_internal_text(state, &output) {
        return Err(AppError::Internal(
            "Palette result could not be written to clipboard".into(),
        ));
    }
    if effect == "replace" {
        state
            .db
            .replace_text_item_or_merge(item_id, &output, &detail.r#type)?;
    }
    Ok(output)
}

/// True when `generation` still owns the armed slot. A superseded reveal
/// thread must exit without touching the clipboard or the newer arming.
fn generation_is_current(slot: &Mutex<Option<ArmedClipboard>>, generation: u64) -> bool {
    slot.lock()
        .ok()
        .and_then(|armed| armed.as_ref().map(|a| a.generation == generation))
        .unwrap_or(false)
}

/// Clears the arming only when it still belongs to `generation`.
fn disarm_if_generation(slot: &Mutex<Option<ArmedClipboard>>, generation: u64) {
    if let Ok(mut armed) = slot.lock() {
        if armed.as_ref().is_some_and(|a| a.generation == generation) {
            *armed = None;
        }
    }
}

/// Copies a secret to the clipboard and arms a 30-second conditional clear:
/// the clipboard is emptied only if it still holds the revealed secret.
/// A locked clipboard is retried; quitting calls [`clear_armed_clipboard`].
/// Each reveal owns a generation so an overlapping reveal thread can never
/// disarm or early-clear a newer secret.
pub fn copy_secret(state: &AppState, id: i64) -> Result<()> {
    let secret = state.vault.get_secret(id, &state.db)?;
    if !write_internal_text(state, &secret) {
        return Err(AppError::Internal(
            "Secret could not be written to clipboard".into(),
        ));
    }
    let hash = secret_hash(&secret);
    let generation = state.clipboard_generation.fetch_add(1, Ordering::SeqCst) + 1;
    let until = std::time::Instant::now()
        + SECRET_CLEAR_DELAY
        + SECRET_CLEAR_RETRY_DELAY * SECRET_CLEAR_RETRIES;
    if let Ok(mut armed) = state.armed_clipboard.lock() {
        *armed = Some(ArmedClipboard {
            hash,
            until,
            generation,
        });
    }
    let armed_slot = Arc::clone(&state.armed_clipboard);
    thread::spawn(move || {
        thread::sleep(SECRET_CLEAR_DELAY);
        for _ in 0..=SECRET_CLEAR_RETRIES {
            // A newer reveal supersedes this thread: exit without
            // touching the clipboard or the new arming.
            if !generation_is_current(&armed_slot, generation) {
                break;
            }
            match read_clipboard_text() {
                Some(current) if secret_hash(&current) == hash => {
                    let _ = write_clipboard_text("");
                    disarm_if_generation(&armed_slot, generation);
                    break;
                }
                Some(_) => {
                    // The user copied something else: stand down.
                    disarm_if_generation(&armed_slot, generation);
                    break;
                }
                None => {
                    // Clipboard is locked by another app: retry while the
                    // arming is still valid.
                    if std::time::Instant::now() >= until {
                        break;
                    }
                    thread::sleep(SECRET_CLEAR_RETRY_DELAY);
                }
            }
        }
    });
    Ok(())
}

/// Clears the clipboard when it still holds an armed secret (quit path).
/// Returns true when the clipboard was cleared.
pub fn clear_armed_clipboard(state: &AppState) -> bool {
    let hash = match state.armed_clipboard.lock() {
        Ok(armed) => match armed.as_ref() {
            Some(entry) => entry.hash,
            None => return false,
        },
        Err(_) => return false,
    };
    match read_clipboard_text() {
        Some(current) if secret_hash(&current) == hash => {
            let cleared = write_clipboard_text("");
            if cleared {
                if let Ok(mut armed) = state.armed_clipboard.lock() {
                    *armed = None;
                }
            }
            cleared
        }
        Some(_) => {
            if let Ok(mut armed) = state.armed_clipboard.lock() {
                *armed = None;
            }
            false
        }
        None => {
            tracing::warn!("Quit-time clipboard clear skipped: clipboard is locked");
            false
        }
    }
}

/// Manually (re)fetches the page title for a row containing a URL. Returns
/// `true` when a fetch was queued; the result arrives as
/// `AppEvent::TitleFetched`.
pub fn fetch_title(state: &AppState, events: &EventSink, id: i64) -> Result<bool> {
    let detail = state.db.get_history_detail(id)?;
    let Some(url) = extract_first_url(&detail.content) else {
        return Ok(false);
    };
    let events = Arc::clone(events);
    state
        .title_fetcher
        .fetch_async(&url, id, move |event| events(event.into()));
    Ok(true)
}

/// The guard is marked after the write, with the real sequence number.
fn write_internal_text(state: &AppState, text: &str) -> bool {
    if !write_clipboard_text(text) {
        return false;
    }
    state.write_guard.mark_internal(get_sequence_number(), text);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn armed(generation: u64) -> Option<ArmedClipboard> {
        Some(ArmedClipboard {
            hash: [7u8; 32],
            until: std::time::Instant::now() + Duration::from_secs(90),
            generation,
        })
    }

    #[test]
    fn stale_generation_never_disarms_a_newer_reveal() {
        let slot = Mutex::new(armed(2));
        // The older reveal thread fires first: it must stand down.
        disarm_if_generation(&slot, 1);
        assert!(
            slot.lock().unwrap().is_some(),
            "a stale thread must not disarm the newer reveal"
        );
        assert!(generation_is_current(&slot, 2));
        assert!(!generation_is_current(&slot, 1));
        // The owning thread still disarms normally.
        disarm_if_generation(&slot, 2);
        assert!(slot.lock().unwrap().is_none());
    }

    #[test]
    fn empty_slot_has_no_current_generation() {
        let slot: Mutex<Option<ArmedClipboard>> = Mutex::new(None);
        assert!(!generation_is_current(&slot, 1));
        disarm_if_generation(&slot, 1); // must not panic
    }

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
