//! AEAD-protected SQLite records. The 256-bit master key comes from iOS Keychain.
//! No tokens/passwords are persisted. Scope binding prevents swapping accounts.
use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use anyhow::{ensure, Context, Result};
use rand::{rngs::OsRng, RngCore};
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};
use zeroize::Zeroizing;

pub struct Vault {
    db: Mutex<Connection>,
    cipher: Aes256Gcm,
    _lock: std::fs::File,
}
impl Vault {
    pub fn open(root: &Path, key: &[u8]) -> Result<Arc<Self>> {
        ensure!(key.len() == 32, "invalid Keychain key");
        std::fs::create_dir_all(root)?;
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join("vault.lock"))?;
        lock.try_lock().context("Relay vault is already open")?;
        let db = Connection::open(root.join("vault.db"))?;
        db.busy_timeout(std::time::Duration::from_secs(3))?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; CREATE TABLE IF NOT EXISTS records(id TEXT PRIMARY KEY, ciphertext BLOB NOT NULL);")?;
        let vault = Arc::new(Self {
            db: Mutex::new(db),
            cipher: Aes256Gcm::new_from_slice(key)
                .map_err(|_| anyhow::anyhow!("invalid Keychain key"))?,
            _lock: lock,
        });
        if let Some(check) = vault.load("key-check-v1")? {
            ensure!(&*check == b"Relay vault v1", "incorrect vault key");
        } else {
            let count: i64 = vault
                .db
                .lock()
                .map_err(|_| anyhow::anyhow!("vault unavailable"))?
                .query_row("SELECT count(*) FROM records", [], |r| r.get(0))?;
            ensure!(
                count == 0,
                "vault key check missing; refusing to replace saved keys"
            );
            vault.save("key-check-v1", b"Relay vault v1")?;
        }
        Ok(vault)
    }
    pub fn load(&self, scope: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("vault unavailable"))?;
        let data: Option<Vec<u8>> = db
            .query_row(
                "SELECT ciphertext FROM records WHERE id=?1",
                [hex::encode(Sha256::digest(scope))],
                |r| r.get(0),
            )
            .optional()?;
        data.map(|data| {
            ensure!(
                data.len() >= 29 && data[0] == 1 && data.len() <= 64 * 1024 * 1024 + 29,
                "invalid encrypted record"
            );
            self.cipher
                .decrypt(
                    Nonce::from_slice(&data[1..13]),
                    Payload {
                        msg: &data[13..],
                        aad: scope.as_bytes(),
                    },
                )
                .map(Zeroizing::new)
                .map_err(|_| {
                    anyhow::anyhow!(
                        "Cannot unlock saved messages; Keychain key or encrypted data changed"
                    )
                })
        })
        .transpose()
    }
    pub fn save(&self, scope: &str, bytes: &[u8]) -> Result<()> {
        ensure!(
            bytes.len() <= 64 * 1024 * 1024,
            "local cache budget reached"
        );
        let mut nonce = [0; 12];
        OsRng.fill_bytes(&mut nonce);
        let ciphertext = self
            .cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: bytes,
                    aad: scope.as_bytes(),
                },
            )
            .map_err(|_| anyhow::anyhow!("local encryption failed"))?;
        let mut record = Vec::with_capacity(ciphertext.len() + 13);
        record.push(1);
        record.extend_from_slice(&nonce);
        record.extend_from_slice(&ciphertext);
        self.db.lock().map_err(|_| anyhow::anyhow!("vault unavailable"))?.execute("INSERT INTO records VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET ciphertext=excluded.ciphertext", params![hex::encode(Sha256::digest(scope)),record])?;
        Ok(())
    }
}
pub struct AccountStore {
    pub vault: Arc<Vault>,
    pub scope: String,
}
impl relay_sdk::StateStore for AccountStore {
    fn load(&self) -> Result<Option<Zeroizing<Vec<u8>>>> {
        self.vault.load(&self.scope)
    }
    fn save(&self, bytes: &[u8]) -> Result<()> {
        self.vault.save(&self.scope, bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restart_scope_tampering_and_missing_key_fail_closed() {
        let path =
            std::env::temp_dir().join(format!("relay-mobile-vault-{}", rand::random::<u64>()));
        let vault = Vault::open(&path, &[7; 32]).unwrap();
        vault.save("alice", b"private local history").unwrap();
        assert!(vault.load("bob").unwrap().is_none());
        assert!(Vault::open(&path, &[7; 32]).is_err());
        drop(vault);
        assert!(Vault::open(&path, &[8; 32]).is_err());
        let vault = Vault::open(&path, &[7; 32]).unwrap();
        assert_eq!(
            &*vault.load("alice").unwrap().unwrap(),
            b"private local history"
        );
        vault
            .db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO records SELECT ?1,ciphertext FROM records WHERE id=?2",
                params![
                    hex::encode(Sha256::digest("bob")),
                    hex::encode(Sha256::digest("alice"))
                ],
            )
            .unwrap();
        assert!(
            vault.load("bob").is_err(),
            "AEAD must reject a swapped account record"
        );
        vault
            .db
            .lock()
            .unwrap()
            .execute(
                "UPDATE records SET ciphertext=zeroblob(40) WHERE id=?1",
                [hex::encode(Sha256::digest("alice"))],
            )
            .unwrap();
        assert!(vault.load("alice").is_err());
        drop(vault);
        std::fs::remove_dir_all(path).unwrap();
    }
}
