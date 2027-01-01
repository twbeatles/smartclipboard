//! Shared internal-clipboard write helper (Single Responsibility: guard
//! marking). Every internal write marks the guard AFTER the write with the
//! real sequence number so the capture pipeline recognizes its own echo.

use crate::app_state::AppState;
use crate::clipboard::win32::{get_sequence_number, write_clipboard_text};

/// The guard is marked after the write, with the real sequence number.
pub(crate) fn write_internal_text(state: &AppState, text: &str) -> bool {
    if !write_clipboard_text(text) {
        return false;
    }
    state.write_guard.mark_internal(get_sequence_number(), text);
    true
}
