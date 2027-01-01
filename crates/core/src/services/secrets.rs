//! Vault-secret clipboard handling (Single Responsibility: timed clear).
//!
//! Copies a secret and arms a conditional clear: the clipboard is emptied
//! only while it still holds the revealed secret. Each reveal owns a
//! generation so an overlapping reveal thread can never disarm or
//! early-clear a newer secret. Quitting calls [`clear_armed_clipboard`].

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::app_state::AppState;
use crate::app_state::ArmedClipboard;
use crate::clipboard::win32::{read_clipboard_text, write_clipboard_text};
use crate::errors::{AppError, Result};

use super::internal::write_internal_text;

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
}
