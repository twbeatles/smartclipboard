//! Secret rows (Single Responsibility: encrypted CRUD).
//!
//! Reads and writes hold `rotation` so a concurrent password change cannot
//! leave a row encrypted with the retired key.

use rusqlite::params;

use crate::database::Database;
use crate::errors::{AppError, Result};

use super::types::{VaultItem, VaultManager};

impl VaultManager {
    pub fn add_secret(&self, label: &str, secret_text: &str, db: &Database) -> Result<i64> {
        self.touch();
        let _rot = self
            .rotation
            .lock()
            .map_err(|e| AppError::Internal(format!("Vault rotation lock poisoned: {}", e)))?;
        let lock = self
            .fernet
            .lock()
            .map_err(|e| AppError::Internal(format!("Vault lock poisoned: {}", e)))?;
        let fernet = lock
            .as_ref()
            .ok_or_else(|| AppError::Crypto("Vault is locked".into()))?;

        let token = fernet.encrypt(secret_text.as_bytes(), None, None)?;
        let token_bytes = token.into_bytes();

        db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO secure_vault (label, encrypted_content, created_at) \
                 VALUES (?, ?, datetime('now', 'localtime'))",
                params![label, token_bytes],
            )?;
            Ok(conn.last_insert_rowid())
        })
    }

    pub fn get_secret(&self, item_id: i64, db: &Database) -> Result<String> {
        self.touch();
        // A read racing a rotation could fetch a row already re-encrypted
        // with the new key while `fernet` still holds the old one.
        let _rot = self
            .rotation
            .lock()
            .map_err(|e| AppError::Internal(format!("Vault rotation lock poisoned: {}", e)))?;
        let lock = self
            .fernet
            .lock()
            .map_err(|e| AppError::Internal(format!("Vault lock poisoned: {}", e)))?;
        let fernet = lock
            .as_ref()
            .ok_or_else(|| AppError::Crypto("Vault is locked".into()))?;

        let cipher_bytes: Vec<u8> = db.with_conn(|conn| {
            conn.query_row(
                "SELECT encrypted_content FROM secure_vault WHERE id = ?",
                params![item_id],
                |r| r.get(0),
            )
            .map_err(AppError::from)
        })?;

        let token_str = String::from_utf8_lossy(&cipher_bytes);
        let decrypted = fernet.decrypt(&token_str)?;
        String::from_utf8(decrypted).map_err(|e| AppError::Crypto(e.to_string()))
    }

    pub fn list_secrets(&self, db: &Database) -> Result<Vec<VaultItem>> {
        self.touch();
        db.with_conn(|conn| {
            let mut stmt =
                conn.prepare("SELECT id, label, created_at FROM secure_vault ORDER BY id DESC")?;
            let rows = stmt.query_map([], |row| {
                Ok(VaultItem {
                    id: row.get(0)?,
                    label: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    created_at: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                })
            })?;
            let mut items = Vec::new();
            for r in rows {
                items.push(r?);
            }
            Ok(items)
        })
    }

    pub fn delete_secret(&self, item_id: i64, db: &Database) -> Result<()> {
        self.touch();
        let _rot = self
            .rotation
            .lock()
            .map_err(|e| AppError::Internal(format!("Vault rotation lock poisoned: {}", e)))?;
        db.with_conn(|conn| {
            conn.execute("DELETE FROM secure_vault WHERE id = ?", params![item_id])?;
            Ok(())
        })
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
    fn concurrent_add_during_password_change_stays_readable() {
        use std::sync::Arc;
        let (_dir, db) = temp_db("vault_rotation.db");
        let manager = Arc::new(VaultManager::new());
        manager
            .set_master_password("rotation-test-1", &db)
            .expect("setup");
        for round in 0..3 {
            let db = Database::open_read_write(db.path()).expect("reopen");
            for i in 0..20 {
                manager
                    .add_secret(&format!("base-{round}-{i}"), "base-secret", &db)
                    .expect("base add");
            }
            let new_pwd = format!("rotation-test-{}", round + 2);
            let adder_manager = Arc::clone(&manager);
            let adder_db = Database::open_read_write(db.path()).expect("reopen");
            let adder = std::thread::spawn(move || {
                for i in 0..10 {
                    let _ = adder_manager.add_secret(
                        &format!("race-{round}-{i}"),
                        "race-secret",
                        &adder_db,
                    );
                }
            });
            manager
                .change_master_password(
                    &format!("rotation-test-{}", round + 1),
                    &new_pwd,
                    &Database::open_read_write(db.path()).expect("reopen"),
                )
                .expect("change");
            adder.join().expect("adder thread");
            // Every row written before, during, or after the rotation must
            // decrypt with the new password.
            let check_db = Database::open_read_write(db.path()).expect("reopen");
            assert!(manager.unlock(&new_pwd, &check_db).expect("unlock"));
            let items = manager.list_secrets(&check_db).expect("list");
            for item in &items {
                let secret = manager.get_secret(item.id, &check_db).expect("readable");
                assert!(secret == "base-secret" || secret == "race-secret");
            }
            assert!(!items.is_empty());
        }
    }

    #[test]
    fn poisoned_vault_lock_returns_error_instead_of_panicking() {
        let (_dir, db) = temp_db("vault_poison.db");
        let manager = VaultManager::new();
        manager
            .set_master_password("correct-horse-9!", &db)
            .expect("setup");
        // Poison the mutex: panic while holding the guard.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = manager.fernet.lock().unwrap();
            panic!("intentional poison");
        }));
        assert!(manager.fernet.lock().is_err());
        let result = manager.get_secret(1, &db);
        assert!(matches!(result, Err(AppError::Internal(_))));
    }
}
