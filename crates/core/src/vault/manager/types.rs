//! Vault session state (Single Responsibility: lock + idle timeout).
//!
//! `rotation` serializes password rotation against secret reads/writes:
//! without this, a row added between the change snapshot and the
//! re-encryption write would stay encrypted with the retired key.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::super::fernet::Fernet;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultItem {
    pub id: i64,
    pub label: String,
    pub created_at: String,
}

pub struct VaultManager {
    pub(crate) is_unlocked: AtomicBool,
    pub(crate) fernet: Mutex<Option<Fernet>>,
    pub(crate) last_activity: Mutex<Instant>,
    pub(crate) lock_timeout: Duration,
    /// Serializes password rotation against secret reads/writes: without
    /// this, a row added between the change snapshot and the re-encryption
    /// write would stay encrypted with the retired key.
    pub(crate) rotation: Mutex<()>,
}

impl Default for VaultManager {
    fn default() -> Self {
        Self::new()
    }
}

impl VaultManager {
    pub fn new() -> Self {
        Self {
            is_unlocked: AtomicBool::new(false),
            fernet: Mutex::new(None),
            last_activity: Mutex::new(Instant::now()),
            lock_timeout: Duration::from_secs(300), // 5 minutes default
            rotation: Mutex::new(()),
        }
    }

    pub fn is_unlocked(&self) -> bool {
        if self.is_unlocked.load(Ordering::SeqCst) {
            if let Ok(last) = self.last_activity.lock() {
                if last.elapsed() > self.lock_timeout {
                    self.lock();
                    return false;
                }
            }
            return true;
        }
        false
    }

    pub fn lock(&self) {
        self.is_unlocked.store(false, Ordering::SeqCst);
        if let Ok(mut lock) = self.fernet.lock() {
            *lock = None;
        }
    }

    pub(crate) fn touch(&self) {
        if let Ok(mut lock) = self.last_activity.lock() {
            *lock = Instant::now();
        }
    }
}
