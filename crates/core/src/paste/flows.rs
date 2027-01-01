//! Paste flows (Single Responsibility: copy + simulated Ctrl+V).
//!
//! `paste_item` targets one history row; `paste_last` targets the newest
//! pasteable row (newest-copy-first; pinned-first ordering does NOT apply).
//! Both write with the shared internal guard and simulate Ctrl+V.

use std::thread;
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;

use crate::app_state::AppState;
use crate::clipboard::image_reader::png_to_dib;
use crate::clipboard::internal_guard::InternalWriteGuard;
use crate::clipboard::win32::{
    get_sequence_number, write_clipboard_dib, write_clipboard_files, write_clipboard_text,
};
use crate::database::file_paths::{file_content_from_paths, file_paths_from_content};
use crate::errors::{AppError, Result};

use super::copy::copy_item;
use super::key::simulate_ctrl_v;

/// Copies a history row to the clipboard and pastes it into the focused
/// window via simulated Ctrl+V.
pub fn paste_item(state: &AppState, guard: &InternalWriteGuard, item_id: i64) -> Result<()> {
    copy_item(state, guard, item_id)?;
    // Short wait to allow the target focused window to read clipboard
    thread::sleep(Duration::from_millis(100));
    if simulate_ctrl_v() {
        Ok(())
    } else {
        Err(AppError::Internal("Paste failed".into()))
    }
}

/// User-facing message for a failed global recent-paste. A missing file
/// is the user's data situation; anything else is an internal failure.
pub fn paste_last_failure_notice(error: &AppError) -> &'static str {
    match error {
        AppError::NotFound(_) => "복원 가능한 파일이 없어 붙여넣지 못했습니다.",
        _ => "최근 항목을 붙여넣지 못했습니다.",
    }
}

/// Retrieves the most recent pasteable item, writes it to the clipboard
/// with the shared internal guard, and simulates Ctrl+V.
///
/// Recency is strictly newest-copy-first (pinned-first ordering does NOT
/// apply here). The guard is marked AFTER the write with the real clipboard
/// sequence number so the capture pipeline recognizes its own echo.
pub fn paste_last(state: &AppState, guard: &InternalWriteGuard) -> Result<()> {
    if let Some(latest) = state.db.latest_paste_candidate()? {
        let wrote = if latest.r#type == "FILE" {
            let paths = file_paths_from_content(&latest.content);
            let available: Vec<String> = paths
                .into_iter()
                .filter(|p| std::path::Path::new(p).exists())
                .collect();
            if available.is_empty() {
                return Err(AppError::NotFound(
                    "복원 가능한 파일이 없어 클립보드를 변경하지 않았습니다.".into(),
                ));
            }
            let ok = write_clipboard_files(&available);
            if ok {
                guard.mark_internal(get_sequence_number(), &file_content_from_paths(&available));
            }
            ok
        } else if latest.r#type == "IMAGE" {
            let png = state
                .db
                .get_history_detail(latest.id)
                .ok()
                .and_then(|detail| detail.image_data_base64)
                .and_then(|data| BASE64.decode(data).ok());
            match png.as_ref().and_then(|bytes| png_to_dib(bytes)) {
                Some(dib) if write_clipboard_dib(&dib) => {
                    guard.mark_internal_bytes(
                        get_sequence_number(),
                        png.as_ref().expect("decoded above"),
                    );
                    true
                }
                _ => false,
            }
        } else if write_clipboard_text(&latest.content) {
            let seq = get_sequence_number();
            guard.mark_internal(seq, &latest.content);
            true
        } else {
            false
        };
        if wrote {
            // Short wait to allow the target focused window to read clipboard
            thread::sleep(Duration::from_millis(100));
            if simulate_ctrl_v() {
                return Ok(());
            }
        }
    }
    Err(AppError::Internal("Paste last failed".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_failure_notice_names_a_missing_file() {
        assert_eq!(
            paste_last_failure_notice(&AppError::NotFound("gone".into())),
            "복원 가능한 파일이 없어 붙여넣지 못했습니다."
        );
        assert_eq!(
            paste_last_failure_notice(&AppError::Internal("Paste last failed".into())),
            "최근 항목을 붙여넣지 못했습니다."
        );
    }
}
