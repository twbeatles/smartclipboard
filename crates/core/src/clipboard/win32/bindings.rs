//! Raw Win32 bindings (Single Responsibility: FFI surface + alloc).
//!
//! Owns the clipboard format constants, the message-window structs, the
//! `user32`/`kernel32` externs and the shared staged-write helper used by
//! the text/DIB/file writers.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::thread;

pub const CF_UNICODETEXT: u32 = 13;
pub const CF_HDROP: u32 = 15;
pub const CF_DIB: u32 = 8;
pub const WM_CLIPBOARDUPDATE: u32 = 0x031D;
pub(crate) const GMEM_MOVEABLE: u32 = 0x0002;
pub(crate) const HWND_MESSAGE: isize = -3;

#[repr(C)]
#[allow(clippy::upper_case_acronyms)]
pub(crate) struct WNDCLASSW {
    pub(crate) style: u32,
    pub(crate) lpfn_wnd_proc: unsafe extern "system" fn(isize, u32, usize, isize) -> isize,
    pub(crate) cb_cls_extra: i32,
    pub(crate) cb_wnd_extra: i32,
    pub(crate) h_instance: isize,
    pub(crate) h_icon: isize,
    pub(crate) h_cursor: isize,
    pub(crate) hbr_background: isize,
    pub(crate) lpsz_menu_name: *const u16,
    pub(crate) lpsz_class_name: *const u16,
}

#[repr(C)]
#[allow(clippy::upper_case_acronyms)]
pub(crate) struct POINT {
    pub(crate) x: i32,
    pub(crate) y: i32,
}

#[repr(C)]
#[allow(clippy::upper_case_acronyms)]
pub(crate) struct MSG {
    pub(crate) hwnd: isize,
    pub(crate) message: u32,
    pub(crate) w_param: usize,
    pub(crate) l_param: isize,
    pub(crate) time: u32,
    pub(crate) pt: POINT,
}

#[link(name = "user32")]
extern "system" {
    pub(crate) fn GetClipboardSequenceNumber() -> u32;
    pub(crate) fn OpenClipboard(hwnd: isize) -> i32;
    pub(crate) fn CloseClipboard() -> i32;
    pub(crate) fn EmptyClipboard() -> i32;
    pub(crate) fn GetClipboardData(format: u32) -> isize;
    pub(crate) fn SetClipboardData(format: u32, hmem: isize) -> isize;
    #[allow(dead_code)]
    pub(crate) fn IsClipboardFormatAvailable(format: u32) -> i32;
    pub(crate) fn AddClipboardFormatListener(hwnd: isize) -> i32;
    pub(crate) fn RemoveClipboardFormatListener(hwnd: isize) -> i32;
    pub(crate) fn RegisterClassW(lp_wnd_class: *const WNDCLASSW) -> u16;
    pub(crate) fn CreateWindowExW(
        dw_ex_style: u32,
        lp_class_name: *const u16,
        lp_window_name: *const u16,
        dw_style: u32,
        x: i32,
        y: i32,
        n_width: i32,
        n_height: i32,
        h_wnd_parent: isize,
        h_menu: isize,
        h_instance: isize,
        lp_param: *mut std::ffi::c_void,
    ) -> isize;
    pub(crate) fn DestroyWindow(hwnd: isize) -> i32;
    pub(crate) fn DefWindowProcW(hwnd: isize, msg: u32, w_param: usize, l_param: isize) -> isize;
    pub(crate) fn GetMessageW(
        lp_msg: *mut MSG,
        hwnd: isize,
        w_msg_filter_min: u32,
        w_msg_filter_max: u32,
    ) -> i32;
    pub(crate) fn TranslateMessage(lp_msg: *const MSG) -> i32;
    pub(crate) fn DispatchMessageW(lp_msg: *const MSG) -> isize;
    pub(crate) fn PostMessageW(hwnd: isize, msg: u32, w_param: usize, l_param: isize) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    pub(crate) fn GlobalLock(hmem: isize) -> *mut std::ffi::c_void;
    pub(crate) fn GlobalUnlock(hmem: isize) -> i32;
    pub(crate) fn GlobalSize(hmem: isize) -> usize;
    pub(crate) fn GlobalAlloc(flags: u32, bytes: usize) -> isize;
    pub(crate) fn GlobalFree(hmem: isize) -> isize;
    pub(crate) fn GetModuleHandleW(lp_module_name: *const u16) -> isize;
}

pub fn get_sequence_number() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

pub(crate) fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

/// Length of a NUL-terminated UTF-16 string bounded by `units.len()`.
///
/// Returns the index of the first NUL, or `units.len()` when no NUL occurs
/// within the bound. Callers size the bound from `GlobalSize`, so an
/// unterminated payload truncates instead of over-reading.
pub(crate) fn utf16_nul_len(units: &[u16]) -> usize {
    units.iter().position(|&u| u == 0).unwrap_or(units.len())
}

/// Staged clipboard write with bounded retry: allocate, copy, empty, set.
/// Reports failure instead of claiming success: the previous clipboard
/// content is left untouched when staging the new data fails. Once the
/// clipboard has been emptied, a failed `SetClipboardData` cannot bring
/// the previous content back; callers keep the database row unchanged.
pub(crate) fn write_clipboard_data<T: Copy>(format: u32, data: &[T]) -> bool {
    unsafe {
        for _ in 0..5 {
            if OpenClipboard(0) != 0 {
                let mut staged = false;
                let hmem = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(data));
                if hmem != 0 {
                    let ptr = GlobalLock(hmem) as *mut T;
                    if !ptr.is_null() {
                        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
                        GlobalUnlock(hmem);
                        EmptyClipboard();
                        staged = SetClipboardData(format, hmem) != 0;
                    }
                    if !staged {
                        GlobalFree(hmem);
                    }
                }
                CloseClipboard();
                if staged {
                    return true;
                }
            }
            thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::utf16_nul_len;

    #[test]
    fn nul_len_empty_is_zero() {
        assert_eq!(utf16_nul_len(&[]), 0);
    }

    #[test]
    fn nul_len_stops_at_first_nul() {
        let units = [0x48u16, 0x69, 0, 0x21, 0];
        assert_eq!(utf16_nul_len(&units), 2);
    }

    #[test]
    fn nul_len_leading_nul_is_zero() {
        assert_eq!(utf16_nul_len(&[0, 0x41]), 0);
    }

    #[test]
    fn nul_len_unterminated_returns_full_len() {
        // No NUL inside the bound: truncate at the bound instead of
        // reading past it (defense against malformed clipboard data).
        let units = [0x41u16, 0x42, 0x43];
        assert_eq!(utf16_nul_len(&units), 3);
    }
}
