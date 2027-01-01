//! Paste flows: copy rows to the clipboard and simulate Ctrl+V.
//!
//! Split by responsibility (SOLID/SRP): `key` owns SendInput wiring,
//! `copy` owns clipboard writes, `paste` owns the copy-then-paste flows.
//! Re-exported here so `crate::paste::{copy_item, paste_item, ...}`
//! keeps working with no caller changes.

mod copy;
mod flows;
mod key;

pub use copy::copy_item;
pub use flows::{paste_item, paste_last, paste_last_failure_notice};
pub use key::simulate_ctrl_v;
