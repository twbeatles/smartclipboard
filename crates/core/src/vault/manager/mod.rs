//! Encrypted secret store (Fernet + SQLite, 5-minute idle lock).
//!
//! Split by responsibility (SOLID/SRP): `types` owns session state,
//! `password` owns the master-password lifecycle, `secrets` owns
//! encrypted CRUD. Re-exported here so `crate::vault::{VaultItem,
//! VaultManager}` keeps working with no caller changes.

mod password;
mod secrets;
mod types;

pub use types::{VaultItem, VaultManager};
