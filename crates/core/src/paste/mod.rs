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

const INPUT_KEYBOARD: u32 = 1;
const KEYEVENTF_KEYUP: u32 = 0x0002;
const VK_CONTROL: u16 = 0x11;
const VK_V: u16 = 0x56;

#[repr(C)]
#[allow(clippy::upper_case_acronyms)]
struct KEYBDINPUT {
    w_vk: u16,
    w_scan: u16,
    dw_flags: u32,
    time: u32,
    dw_extra_info: usize,
}

#[repr(C)]
#[allow(clippy::upper_case_acronyms)]
struct INPUT {
    r#type: u32,
    ki: KEYBDINPUT,
    // MOUSEINPUT is the largest union member: 8 bytes more than KEYBDINPUT on x64.
    padding: [u8; 8],
}

// SendInput rejects every call whose cbSize differs from the real INPUT size.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<INPUT>() == 40);

#[link(name = "user32")]
extern "system" {
    fn SendInput(c_inputs: u32, p_inputs: *const INPUT, cb_size: i32) -> u32;
    fn GetAsyncKeyState(vk: i32) -> i16;
}

/// Keys that would turn Ctrl+V into another shortcut while the user still
/// holds them, e.g. Shift right after Ctrl+Shift+Z: Shift, Alt, both Win keys.
const OTHER_MODIFIERS: [u16; 4] = [0x10, 0x12, 0x5B, 0x5C];

/// Ctrl+V as (virtual key, flags), releasing the held modifiers first.
fn ctrl_v_strokes(is_down: impl Fn(u16) -> bool) -> Vec<(u16, u32)> {
    OTHER_MODIFIERS
        .into_iter()
        .filter(|vk| is_down(*vk))
        .map(|vk| (vk, KEYEVENTF_KEYUP))
        .chain([
            (VK_CONTROL, 0),
            (VK_V, 0),
            (VK_V, KEYEVENTF_KEYUP),
            (VK_CONTROL, KEYEVENTF_KEYUP),
        ])
        .collect()
}

/// Simulate Ctrl+V key combination via Windows SendInput
pub fn simulate_ctrl_v() -> bool {
    let make_key = |vk: u16, flags: u32| INPUT {
        r#type: INPUT_KEYBOARD,
        ki: KEYBDINPUT {
            w_vk: vk,
            w_scan: 0,
            dw_flags: flags,
            time: 0,
            dw_extra_info: 0,
        },
        padding: [0u8; 8],
    };

    // The high bit of the state is set while the key is down.
    let inputs: Vec<INPUT> = ctrl_v_strokes(|vk| unsafe { GetAsyncKeyState(vk.into()) } < 0)
        .into_iter()
        .map(|(vk, flags)| make_key(vk, flags))
        .collect();

    unsafe {
        let sent = SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
        sent == inputs.len() as u32
    }
}

/// Writes a history row back to the clipboard with the shared internal guard
/// (marked AFTER the write with the real sequence number) and bumps its use
/// count.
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

    #[test]
    fn held_modifiers_are_released_before_ctrl_v() {
        let ctrl_v = [
            (VK_CONTROL, 0),
            (VK_V, 0),
            (VK_V, KEYEVENTF_KEYUP),
            (VK_CONTROL, KEYEVENTF_KEYUP),
        ];
        assert_eq!(ctrl_v_strokes(|_| false), ctrl_v);
        let with_shift = ctrl_v_strokes(|vk| vk == 0x10);
        assert_eq!(with_shift[0], (0x10, KEYEVENTF_KEYUP));
        assert_eq!(with_shift[1..], ctrl_v);
    }
}
