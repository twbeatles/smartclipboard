//! CF_DIB transfer (Single Responsibility: bitmap out).

use super::bindings::{write_clipboard_data, CF_DIB};

/// Writes a CF_DIB bitmap, with the same failure contract as text.
pub fn write_clipboard_dib(dib: &[u8]) -> bool {
    write_clipboard_data(CF_DIB, dib)
}
