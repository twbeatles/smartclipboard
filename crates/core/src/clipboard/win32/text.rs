//! CF_UNICODETEXT transfer (Single Responsibility: text in/out).

use std::thread;

use super::bindings::{to_wide, utf16_nul_len};
use super::bindings::{
    write_clipboard_data, CloseClipboard, GetClipboardData, GlobalLock, GlobalSize, GlobalUnlock,
    OpenClipboard, CF_UNICODETEXT,
};

/// Reads CF_UNICODETEXT from Windows clipboard with bounded retry
pub fn read_clipboard_text() -> Option<String> {
    for _ in 0..5 {
        unsafe {
            if OpenClipboard(0) != 0 {
                let handle = GetClipboardData(CF_UNICODETEXT);
                if handle != 0 {
                    // Bound the NUL scan by the real allocation size: the
                    // clipboard is external input and may lack a terminator.
                    let units = GlobalSize(handle) / 2;
                    let ptr = GlobalLock(handle) as *const u16;
                    if !ptr.is_null() && units > 0 {
                        let slice = std::slice::from_raw_parts(ptr, units);
                        let len = utf16_nul_len(slice);
                        let text = String::from_utf16_lossy(&slice[..len]);
                        GlobalUnlock(handle);
                        CloseClipboard();
                        return Some(text);
                    }
                }
                CloseClipboard();
                return None;
            }
        }
        thread::sleep(std::time::Duration::from_millis(20));
    }
    None
}

/// Writes CF_UNICODETEXT to Windows clipboard.
/// Reports failure instead of claiming success: the previous clipboard
/// content is left untouched when staging the new data fails. Once the
/// clipboard has been emptied, a failed `SetClipboardData` cannot bring
/// the previous content back; callers keep the database row unchanged.
pub fn write_clipboard_text(text: &str) -> bool {
    write_clipboard_data(CF_UNICODETEXT, &to_wide(text))
}
