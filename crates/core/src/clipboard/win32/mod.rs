//! Windows clipboard transfer (text, DIB, files) and change listener.
//!
//! Split by responsibility (SOLID/SRP): `bindings` owns the FFI surface,
//! `text`/`dib`/`files` own each format, `listener` owns the message pump.
//! Re-exported here so `crate::clipboard::win32::{...}` keeps working
//! with no caller changes.

mod bindings;
mod dib;
mod files;
mod listener;
mod text;

pub use bindings::{get_sequence_number, CF_DIB, CF_HDROP, CF_UNICODETEXT, WM_CLIPBOARDUPDATE};
pub use dib::write_clipboard_dib;
pub use files::{build_hdrop_buffer, write_clipboard_files};
pub use listener::{start_clipboard_listener, ClipboardListenerHandle};
pub use text::{read_clipboard_text, write_clipboard_text};
