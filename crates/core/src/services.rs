//! Operations shared by every UI: each one combines the database, the
//! clipboard and the shared write guard, so shells never repeat that logic.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::action_palette::{action_effect, execute_action};
use crate::app_state::AppState;
use crate::clipboard::fetch_title::extract_first_url;
use crate::clipboard::win32::{
    get_sequence_number, read_clipboard_text, start_clipboard_listener, write_clipboard_text,
};
use crate::clipboard::ClipboardPipeline;
use crate::database::Database;
use crate::errors::{AppError, Result};
use crate::events::{AppEvent, EventSink};

const SECRET_CLEAR_DELAY: Duration = Duration::from_secs(30);

/// Opens the database, restores persisted capture flags and purges expired
/// trash.
pub fn open_app_state(db_path: &Path) -> Result<AppState> {
    let db = Database::open_read_write(db_path).or_else(|_| Database::open_read_only(db_path))?;
    let state = AppState::new(db);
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

/// Copies a secret to the clipboard and arms a 30-second conditional clear:
/// the clipboard is emptied only if it still holds the revealed secret.
pub fn copy_secret(state: &AppState, id: i64) -> Result<()> {
    let secret = state.vault.get_secret(id, &state.db)?;
    if !write_internal_text(state, &secret) {
        return Err(AppError::Internal(
            "Secret could not be written to clipboard".into(),
        ));
    }
    thread::spawn(move || {
        thread::sleep(SECRET_CLEAR_DELAY);
        if read_clipboard_text().as_deref() == Some(secret.as_str()) {
            let _ = write_clipboard_text("");
        }
    });
    Ok(())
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
