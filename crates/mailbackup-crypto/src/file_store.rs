use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use rand::rngs::OsRng;
use rand::RngCore;
use tokio::sync::Mutex;
use zeroize::Zeroize;

use mailbackup_core::{CoreError, Result, SecretKey, SecretStore, SecretString};

const MAGIC: &[u8; 5] = b"MBRS1";
const NONCE_LEN: usize = 24;
const KEY_LEN: usize = 32;
const AAD: &[u8] = b"mailbackup-rust secret vault v1";

struct MasterKey([u8; KEY_LEN]);

impl Drop for MasterKey {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// Portable encrypted vault. All secrets are held in memory only while the
/// application runs.
pub struct EncryptedFileStore {
    dir: PathBuf,
    master: Arc<MasterKey>,
    vault: Mutex<BTreeMap<String, String>>,
}

impl EncryptedFileStore {
    pub async fn open(dir: impl AsRef<Path>) -> Result<Self> {
        let dir = dir.as_ref().to_path_buf();
        tokio::fs::create_dir_all(&dir).await?;
        let master = load_or_create_master(&dir).await?;
        let vault_path = dir.join("secrets.enc");
        let mut map = BTreeMap::new();
        if tokio::fs::try_exists(&vault_path).await.unwrap_or(false) {
            let raw = tokio::fs::read(&vault_path).await?;
            let plaintext = decrypt(&master.0, &raw)?;
            map = serde_json::from_slice(&plaintext).map_err(|error| {
                CoreError::Secret(format!("Повреждён файл хранилища секретов: {error}"))
            })?;
        }
        Ok(Self {
            dir,
            master,
            vault: Mutex::new(map),
        })
    }

    pub fn vault_path(&self) -> PathBuf {
        self.dir.join("secrets.enc")
    }

    async fn persist(&self, map: &BTreeMap<String, String>) -> Result<()> {
        let plaintext = serde_json::to_vec(map)?;
        let encrypted = encrypt(&self.master.0, &plaintext)?;
        let path = self.vault_path();
        atomic_write_private(&path, &encrypted).await
    }
}

#[async_trait]
impl SecretStore for EncryptedFileStore {
    fn backend_name(&self) -> &'static str {
        "encrypted-file"
    }

    async fn set(&self, key: &SecretKey, value: &SecretString) -> Result<()> {
        let mut vault = self.vault.lock().await;
        vault.insert(key.storage_key(), value.expose().to_string());
        self.persist(&vault).await
    }

    async fn get(&self, key: &SecretKey) -> Result<Option<SecretString>> {
        let vault = self.vault.lock().await;
        Ok(vault
            .get(&key.storage_key())
            .map(|value| SecretString::new(value.clone())))
    }

    async fn delete(&self, key: &SecretKey) -> Result<()> {
        let mut vault = self.vault.lock().await;
        vault.remove(&key.storage_key());
        self.persist(&vault).await
    }

    async fn contains(&self, key: &SecretKey) -> Result<bool> {
        Ok(self.vault.lock().await.contains_key(&key.storage_key()))
    }
}

async fn load_or_create_master(dir: &Path) -> Result<Arc<MasterKey>> {
    let path = dir.join("master.key");
    if tokio::fs::try_exists(&path).await.unwrap_or(false) {
        let raw = tokio::fs::read(&path).await?;
        if raw.len() != KEY_LEN {
            return Err(CoreError::Secret(
                "Повреждён мастер-ключ хранилища секретов".into(),
            ));
        }
        let mut key = [0_u8; KEY_LEN];
        key.copy_from_slice(&raw);
        return Ok(Arc::new(MasterKey(key)));
    }
    let mut key = [0_u8; KEY_LEN];
    OsRng.fill_bytes(&mut key);
    atomic_write_private(&path, &key).await?;
    Ok(Arc::new(MasterKey(key)))
}

fn encrypt(master: &[u8; KEY_LEN], plaintext: &[u8]) -> Result<Vec<u8>> {
    let cipher = XChaCha20Poly1305::new(Key::from_slice(master));
    let mut nonce_bytes = [0_u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce_bytes),
            Payload {
                msg: plaintext,
                aad: AAD,
            },
        )
        .map_err(|_| CoreError::Secret("Не удалось зашифровать секреты".into()))?;
    let mut output = Vec::with_capacity(MAGIC.len() + NONCE_LEN + ciphertext.len());
    output.extend_from_slice(MAGIC);
    output.extend_from_slice(&nonce_bytes);
    output.extend_from_slice(&ciphertext);
    Ok(output)
}

fn decrypt(master: &[u8; KEY_LEN], raw: &[u8]) -> Result<Vec<u8>> {
    let minimum = MAGIC.len() + NONCE_LEN;
    if raw.len() < minimum || &raw[..MAGIC.len()] != MAGIC {
        return Err(CoreError::Secret(
            "Файл хранилища секретов имеет неверный формат".into(),
        ));
    }
    let nonce = &raw[MAGIC.len()..minimum];
    let cipher = XChaCha20Poly1305::new(Key::from_slice(master));
    cipher
        .decrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: &raw[minimum..],
                aad: AAD,
            },
        )
        .map_err(|_| {
            CoreError::Secret(
                "Не удалось расшифровать секреты: мастер-ключ повреждён или относится к другому \
                 пользователю"
                    .into(),
            )
        })
}

async fn atomic_write_private(path: &Path, data: &[u8]) -> Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    tokio::fs::create_dir_all(parent).await?;
    let temp = parent.join(format!(
        ".mb-tmp-{}-{}",
        uuid_like(),
        path.file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| "secret".into())
    ));
    tokio::fs::write(&temp, data).await?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let permissions = std::fs::Permissions::from_mode(0o600);
        tokio::fs::set_permissions(&temp, permissions).await?;
    }
    #[cfg(windows)]
    {
        if tokio::fs::try_exists(path).await.unwrap_or(false) {
            tokio::fs::remove_file(path).await?;
        }
    }
    tokio::fs::rename(&temp, path).await?;
    Ok(())
}

fn uuid_like() -> String {
    let mut bytes = [0_u8; 8];
    OsRng.fill_bytes(&mut bytes);
    hex_encode(&bytes)
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use mailbackup_core::SecretKind;

    #[tokio::test]
    async fn vault_roundtrip_and_persistence() {
        let dir = tempfile::tempdir().expect("tempdir");
        let key = SecretKey::new(1, SecretKind::Mail);
        {
            let store = EncryptedFileStore::open(dir.path()).await.expect("open");
            store
                .set(&key, &SecretString::new("app-password"))
                .await
                .expect("set");
            assert!(store.contains(&key).await.expect("contains"));
        }
        let reopened = EncryptedFileStore::open(dir.path()).await.expect("reopen");
        assert_eq!(
            reopened
                .get(&key)
                .await
                .expect("get")
                .expect("present")
                .expose(),
            "app-password"
        );
        reopened.delete(&key).await.expect("delete");
        assert!(!reopened.contains(&key).await.expect("contains"));
    }

    #[tokio::test]
    async fn tampered_vault_is_rejected() {
        let dir = tempfile::tempdir().expect("tempdir");
        let key = SecretKey::new(1, SecretKind::Files);
        let store = EncryptedFileStore::open(dir.path()).await.expect("open");
        store
            .set(&key, &SecretString::new("secret"))
            .await
            .expect("set");
        let path = store.vault_path();
        let mut raw = tokio::fs::read(&path).await.expect("read");
        let last = raw.len() - 1;
        raw[last] ^= 0xff;
        tokio::fs::write(&path, raw).await.expect("write");
        assert!(EncryptedFileStore::open(dir.path()).await.is_err());
    }
}
