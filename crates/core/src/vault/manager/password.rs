//! Master-password lifecycle (Single Responsibility: set/unlock/change).
//!
//! Changing the password re-encrypts every row in one transaction: any
//! failure rolls everything back, and rows that cannot be decrypted fail
//! the operation instead of being silently dropped.

use std::sync::atomic::Ordering;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use rusqlite::params;

use super::super::fernet::{derive_key, Fernet, SALT_LEN};
use crate::database::Database;
use crate::errors::{AppError, Result};

use super::types::VaultManager;

impl VaultManager {
    /// Sets master password for the first time
    pub fn set_master_password(&self, password: &str, db: &Database) -> Result<()> {
        // Character count, not bytes: the policy is "8자 이상" and the UI
        // enforces `chars().count()`. A byte check would accept 4 CJK
        // characters (~12 bytes) as a valid master password.
        if password.chars().count() < 8 {
            return Err(AppError::Crypto(
                "Password must be at least 8 characters".into(),
            ));
        }
        let _rot = self
            .rotation
            .lock()
            .map_err(|e| AppError::Internal(format!("Vault rotation lock poisoned: {}", e)))?;

        let mut salt = [0u8; SALT_LEN];
        getrandom::fill(&mut salt)
            .map_err(|e| AppError::Crypto(format!("Failed to generate random salt: {}", e)))?;

        let key_b64 = derive_key(password, &salt)?;
        let fernet = Fernet::from_b64_key(&key_b64)?;
        let verification = fernet.encrypt(b"VAULT_VERIFIED", None, None)?;

        let salt_b64 = BASE64.encode(salt);
        if db.vault_has_password().unwrap_or(false) {
            return Err(AppError::Crypto(
                "Vault is already initialized; use change_master_password".into(),
            ));
        }

        db.with_conn(|conn| {
            conn.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES ('vault_salt', ?)",
                params![salt_b64],
            )?;
            conn.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES ('vault_verification', ?)",
                params![verification],
            )?;
            Ok(())
        })?;

        if let Ok(mut lock) = self.fernet.lock() {
            *lock = Some(fernet);
        }
        self.is_unlocked.store(true, Ordering::SeqCst);
        self.touch();
        Ok(())
    }

    /// Unlock vault with master password
    pub fn unlock(&self, password: &str, db: &Database) -> Result<bool> {
        let (salt_b64, verification) = db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT key, value FROM settings WHERE key IN ('vault_salt', 'vault_verification')",
            )?;
            let mut salt = None;
            let mut verif = None;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            for r in rows {
                let (k, v) = r?;
                if k == "vault_salt" {
                    salt = Some(v);
                } else if k == "vault_verification" {
                    verif = Some(v);
                }
            }
            Ok((salt, verif))
        })?;

        let (salt_b64, verification) = match (salt_b64, verification) {
            (Some(s), Some(v)) => (s, v),
            _ => {
                return Err(AppError::Crypto(
                    "Vault has not been initialized with a password".into(),
                ))
            }
        };

        let salt = BASE64
            .decode(&salt_b64)
            .map_err(|e| AppError::Crypto(format!("Invalid salt encoding: {}", e)))?;

        let key_b64 = derive_key(password, &salt)?;
        let fernet = Fernet::from_b64_key(&key_b64)?;

        match fernet.decrypt(&verification) {
            Ok(bytes) if bytes == b"VAULT_VERIFIED" => {
                if let Ok(mut lock) = self.fernet.lock() {
                    *lock = Some(fernet);
                }
                self.is_unlocked.store(true, Ordering::SeqCst);
                self.touch();
                Ok(true)
            }
            _ => {
                self.lock();
                Ok(false)
            }
        }
    }

    /// Atomically changes master password and re-encrypts all rows in secure_vault.
    /// The whole change is a single transaction: any failure rolls everything
    /// back, and rows that cannot be decrypted fail the operation instead of
    /// being silently dropped.
    pub fn change_master_password(
        &self,
        current_pwd: &str,
        new_pwd: &str,
        db: &Database,
    ) -> Result<()> {
        // Same character-count policy as `set_master_password`.
        if new_pwd.chars().count() < 8 {
            return Err(AppError::Crypto(
                "New password must be at least 8 characters".into(),
            ));
        }
        // Hold across the decrypt snapshot and the re-encryption write so a
        // concurrent `add_secret` cannot slip a row in with the retired key.
        let _rot = self
            .rotation
            .lock()
            .map_err(|e| AppError::Internal(format!("Vault rotation lock poisoned: {}", e)))?;
        if !self.unlock(current_pwd, db)? {
            self.lock();
            return Err(AppError::Crypto(
                "Current password verification failed".into(),
            ));
        }

        let old_salt_b64 = db
            .get_setting("vault_salt")?
            .ok_or_else(|| AppError::Crypto("Vault salt is missing".into()))?;
        let old_salt = BASE64
            .decode(&old_salt_b64)
            .map_err(|e| AppError::Crypto(format!("Invalid salt encoding: {}", e)))?;
        let old_fernet = Fernet::from_b64_key(&derive_key(current_pwd, &old_salt)?)?;

        // 1. Decrypt all existing items (outside the write transaction)
        let existing_items: Vec<(i64, Vec<u8>)> = db.with_conn(|conn| {
            let mut stmt =
                conn.prepare("SELECT id, encrypted_content FROM secure_vault ORDER BY id ASC")?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?))
            })?;
            let mut list = Vec::new();
            for r in rows {
                list.push(r?);
            }
            Ok(list)
        })?;

        let mut reencrypted_items = Vec::with_capacity(existing_items.len());
        for (id, cipher_bytes) in &existing_items {
            let token_str = String::from_utf8_lossy(cipher_bytes);
            let decrypted_plain = old_fernet.decrypt(&token_str).map_err(|e| {
                AppError::Crypto(format!("Vault row id={} cannot be decrypted: {}", id, e))
            })?;
            reencrypted_items.push((*id, decrypted_plain));
        }

        // 2. Generate new salt and key
        let mut new_salt = [0u8; SALT_LEN];
        getrandom::fill(&mut new_salt)
            .map_err(|e| AppError::Crypto(format!("Failed to generate random salt: {}", e)))?;

        let new_key_b64 = derive_key(new_pwd, &new_salt)?;
        let new_fernet = Fernet::from_b64_key(&new_key_b64)?;
        let new_verification = new_fernet.encrypt(b"VAULT_VERIFIED", None, None)?;
        let new_salt_b64 = BASE64.encode(new_salt);

        // 3. Atomically update database; roll back on any failure
        db.with_conn(|conn| {
            conn.execute("BEGIN IMMEDIATE", [])?;
            let outcome: Result<()> = (|| {
                for (id, plain_bytes) in &reencrypted_items {
                    let new_token = new_fernet.encrypt(plain_bytes, None, None)?;
                    conn.execute(
                        "UPDATE secure_vault SET encrypted_content = ? WHERE id = ?",
                        params![new_token.into_bytes(), id],
                    )?;
                }

                conn.execute(
                    "INSERT OR REPLACE INTO settings (key, value) VALUES ('vault_salt', ?)",
                    params![new_salt_b64],
                )?;
                conn.execute(
                    "INSERT OR REPLACE INTO settings (key, value) VALUES ('vault_verification', ?)",
                    params![new_verification],
                )?;
                Ok(())
            })();
            match outcome {
                Ok(()) => {
                    conn.execute("COMMIT", [])?;
                    Ok(())
                }
                Err(e) => {
                    let _ = conn.execute("ROLLBACK", []);
                    Err(e)
                }
            }
        })?;

        if let Ok(mut lock) = self.fernet.lock() {
            *lock = Some(new_fernet);
        }
        self.touch();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;

    fn temp_db(name: &str) -> (tempfile::TempDir, Database) {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = Database::open_read_write(dir.path().join(name)).expect("open");
        (dir, db)
    }

    #[test]
    fn short_multibyte_password_is_rejected_by_character_count() {
        let (_dir, db) = temp_db("vault_pw_chars.db");
        let manager = VaultManager::new();
        // 4 CJK characters are 12 bytes: a byte check would accept them.
        assert!("한글네자".chars().count() < 8);
        assert!("한글네자".len() >= 8);
        assert!(manager.set_master_password("한글네자", &db).is_err());
        assert!(manager
            .set_master_password("한글여덟자입니다테스트", &db)
            .is_ok());
        // Change path enforces the same character-count policy.
        assert!(manager
            .change_master_password("한글여덟자입니다테스트", "짧다", &db)
            .is_err());
        assert!(manager
            .change_master_password("한글여덟자입니다테스트", "새한글여덟자입니다", &db)
            .is_ok());
    }
}
