//! CF_HDROP transfer (Single Responsibility: file list out).

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

use super::bindings::{write_clipboard_data, CF_HDROP};

/// Builds a CF_HDROP (DROPFILES) buffer: a 20-byte header (`pFiles`, `pt`,
/// `fNC`, `fWide=TRUE`) followed by NUL-separated UTF-16LE paths and a final
/// NUL, so Explorer accepts the paste. Pure layout code for unit testing.
pub fn build_hdrop_buffer(paths: &[String]) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(&20u32.to_le_bytes()); // pFiles: header size
    buf.extend_from_slice(&[0u8; 8]); // pt (unused)
    buf.extend_from_slice(&0u32.to_le_bytes()); // fNC
    buf.extend_from_slice(&1u32.to_le_bytes()); // fWide: UTF-16 paths
    for p in paths {
        for unit in OsStr::new(p).encode_wide() {
            buf.extend_from_slice(&unit.to_le_bytes());
        }
        buf.extend_from_slice(&[0u8, 0u8]);
    }
    buf.extend_from_slice(&[0u8, 0u8]); // double-NUL terminator
    buf
}

/// Writes file paths to the clipboard as CF_HDROP so Explorer accepts a
/// paste. Reports failure instead of claiming success.
pub fn write_clipboard_files(paths: &[String]) -> bool {
    if paths.is_empty() {
        return false;
    }
    write_clipboard_data(CF_HDROP, &build_hdrop_buffer(paths))
}

#[cfg(test)]
mod tests {
    #[test]
    fn hdrop_buffer_layout_is_explorer_compatible() {
        let buf = super::build_hdrop_buffer(&["C:\\a.txt".to_string(), "D:\\b c.txt".to_string()]);
        assert!(buf.len() > 22);
        assert_eq!(&buf[0..4], &20u32.to_le_bytes()); // pFiles
        assert_eq!(&buf[16..20], &1u32.to_le_bytes()); // fWide
        assert_eq!(&buf[buf.len() - 4..], &[0, 0, 0, 0]); // double NUL
    }

    #[test]
    fn hdrop_empty_paths_write_fails_fast() {
        // Returns before touching the real clipboard.
        assert!(!super::write_clipboard_files(&[]));
    }
}
