//! Clipboard writes for history rows (Single Responsibility: copy).
//!
//! Writes a history row back to the clipboard with the shared internal
//! guard (marked AFTER the write with the real sequence number) and bumps
//! its use count.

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

pub fn copy_item(state: &AppState, guard: &InternalWriteGuard, item_id: i64) -> Result<()> {
    let detail = state.db.get_history_detail(item_id)?;
    if detail.r#type == "IMAGE" {
        let png = detail
            .image_data_base64
            .and_then(|data| BASE64.decode(data).ok())
            .ok_or_else(|| AppError::Internal("Image item has no image data".into()))?;
        let written = png_to_dib(&png).is_some_and(|dib| write_clipboard_dib(&dib));
        if !written {
            return Err(AppError::Internal(
                "Image could not be written to clipboard".into(),
            ));
        }
        guard.mark_internal_bytes(get_sequence_number(), &png);
    } else if detail.r#type == "FILE" {
        let paths = file_paths_from_content(&detail.content);
        let available: Vec<String> = paths
            .into_iter()
            .filter(|p| std::path::Path::new(p).exists())
            .collect();
        if available.is_empty() {
            return Err(AppError::NotFound(
                "복원 가능한 파일이 없어 클립보드를 변경하지 않았습니다.".into(),
            ));
        }
        if !write_clipboard_files(&available) {
            return Err(AppError::Internal(
                "File list could not be written to clipboard".into(),
            ));
        }
        // The pipeline recomputes content from the pasted files, which may
        // exclude missing paths: mark with the pasted set, not the row.
        guard.mark_internal(get_sequence_number(), &file_content_from_paths(&available));
    } else {
        if !write_clipboard_text(&detail.content) {
            return Err(AppError::Internal(
                "Item could not be written to clipboard".into(),
            ));
        }
        guard.mark_internal(get_sequence_number(), &detail.content);
    }
    state.db.increment_use_count(item_id)
}
