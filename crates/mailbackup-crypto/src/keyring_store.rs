use async_trait::async_trait;

use mailbackup_core::{CoreError, Result, SecretKey, SecretStore, SecretString};

/// Native Windows Credential Manager / macOS Keychain backend.
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub struct KeyringSecretStore {
    service: String,
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
impl KeyringSecretStore {
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
#[async_trait]
impl SecretStore for KeyringSecretStore {
    fn backend_name(&self) -> &'static str {
        "os-keyring"
    }

    async fn set(&self, key: &SecretKey, value: &SecretString) -> Result<()> {
        let service = self.service.clone();
        let user = key.storage_key();
        let secret = value.expose().to_string();
        tokio::task::spawn_blocking(move || {
            let entry = keyring::Entry::new(&service, &user).map_err(|error| error.to_string())?;
            entry
                .set_password(&secret)
                .map_err(|error| error.to_string())
        })
        .await
        .map_err(|error| CoreError::Secret(format!("Keyring task: {error}")))?
        .map_err(|error| CoreError::Secret(format!("Не удалось сохранить секрет: {error}")))
    }

    async fn get(&self, key: &SecretKey) -> Result<Option<SecretString>> {
        let service = self.service.clone();
        let user = key.storage_key();
        let result = tokio::task::spawn_blocking(move || {
            let entry = keyring::Entry::new(&service, &user).map_err(|error| error.to_string())?;
            match entry.get_password() {
                Ok(password) => Ok(Some(password)),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(error) => Err(error.to_string()),
            }
        })
        .await
        .map_err(|error| CoreError::Secret(format!("Keyring task: {error}")))?
        .map_err(|error| CoreError::Secret(format!("Не удалось прочитать секрет: {error}")))?;
        Ok(result.map(SecretString::new))
    }

    async fn delete(&self, key: &SecretKey) -> Result<()> {
        let service = self.service.clone();
        let user = key.storage_key();
        let result = tokio::task::spawn_blocking(move || {
            let entry = keyring::Entry::new(&service, &user).map_err(|error| error.to_string())?;
            match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(error) => Err(error.to_string()),
            }
        })
        .await
        .map_err(|error| CoreError::Secret(format!("Keyring task: {error}")))?;
        result.map_err(|error| CoreError::Secret(format!("Не удалось удалить секрет: {error}")))
    }

    async fn healthcheck(&self) -> Result<()> {
        let key = SecretKey::new(0, mailbackup_core::SecretKind::Smtp);
        self.set(&key, &SecretString::new("probe")).await?;
        let value = self.get(&key).await?;
        self.delete(&key).await?;
        if value.as_ref().map(|value| value.expose()) == Some("probe") {
            Ok(())
        } else {
            Err(CoreError::Secret("Keyring healthcheck failed".into()))
        }
    }
}
