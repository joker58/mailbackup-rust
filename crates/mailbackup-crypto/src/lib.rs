//! Secret storage.
//!
//! Two implementations are provided:
//!
//! * [`EncryptedFileStore`] — portable XChaCha20-Poly1305 vault. The random
//!   256-bit master key lives in a `0600` file inside the per-user application
//!   data directory, so the vault is bound to the OS user account and works on
//!   headless Linux where Secret Service is unavailable.
//! * [`KeyringSecretStore`] — native Windows Credential Manager / macOS
//!   Keychain. Used automatically on those platforms when available.
//!
//! Passwords never reach SQLite, logs or the archive.

mod file_store;
#[cfg(any(target_os = "windows", target_os = "macos"))]
mod keyring_store;
mod mask;

use std::path::Path;
use std::sync::Arc;

use mailbackup_core::{Result, SecretStore, SecretsBackend};

pub use file_store::EncryptedFileStore;
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub use keyring_store::KeyringSecretStore;
pub use mask::{mask_secret, mask_userinfo};

pub const KEYRING_SERVICE: &str = "ru.mailbackup.rust";

/// Opens the configured secret backend, falling back to the encrypted file
/// vault in `Auto` mode. Uses the default keychain service.
pub async fn open_secret_store(
    data_dir: &Path,
    backend: SecretsBackend,
) -> Result<Arc<dyn SecretStore>> {
    open_secret_store_with_service(data_dir, backend, KEYRING_SERVICE).await
}

/// Like [`open_secret_store`], but isolates non-default profiles (for example
/// temporary test data directories) under a distinct keychain service.
pub async fn open_secret_store_with_service(
    data_dir: &Path,
    backend: SecretsBackend,
    keyring_service: &str,
) -> Result<Arc<dyn SecretStore>> {
    let vault_dir = data_dir.join("secrets");
    match backend {
        SecretsBackend::EncryptedFile => Ok(Arc::new(EncryptedFileStore::open(&vault_dir).await?)),
        SecretsBackend::OsKeyring => os_keyring(keyring_service).await,
        SecretsBackend::Auto => {
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            {
                let store = KeyringSecretStore::new(keyring_service);
                match store.healthcheck().await {
                    Ok(()) => return Ok(Arc::new(store)),
                    Err(error) => {
                        tracing::warn!(
                            error = %error,
                            "OS keyring недоступен, используется зашифрованный файл"
                        );
                    }
                }
            }
            Ok(Arc::new(EncryptedFileStore::open(&vault_dir).await?))
        }
    }
}

async fn os_keyring(service: &str) -> Result<Arc<dyn SecretStore>> {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let store = KeyringSecretStore::new(service);
        store.healthcheck().await?;
        Ok(Arc::new(store))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = service;
        Err(mailbackup_core::CoreError::Secret(
            "Системный keyring недоступен на этой платформе; выберите encrypted_file".into(),
        ))
    }
}
