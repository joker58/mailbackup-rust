use std::fmt;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use crate::error::Result;
use crate::model::AccountId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SecretKind {
    Mail,
    Files,
    Contacts,
    Calendar,
    Smtp,
    /// Global key for encrypted archive files (account id 0).
    Archive,
    /// Global S3 secret key (account id 0).
    S3,
    /// Global application-lock password hash (account id 0).
    AppLock,
    /// Global OAuth client secret (account id 0).
    OAuthClient,
}

impl SecretKind {
    pub const ALL: [SecretKind; 9] = [
        SecretKind::Mail,
        SecretKind::Files,
        SecretKind::Contacts,
        SecretKind::Calendar,
        SecretKind::Smtp,
        SecretKind::Archive,
        SecretKind::S3,
        SecretKind::AppLock,
        SecretKind::OAuthClient,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            SecretKind::Mail => "mail",
            SecretKind::Files => "files",
            SecretKind::Contacts => "contacts",
            SecretKind::Calendar => "calendar",
            SecretKind::Smtp => "smtp",
            SecretKind::Archive => "archive",
            SecretKind::S3 => "s3",
            SecretKind::AppLock => "applock",
            SecretKind::OAuthClient => "oauth_client",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "mail" => Some(SecretKind::Mail),
            "files" => Some(SecretKind::Files),
            "contacts" => Some(SecretKind::Contacts),
            "calendar" => Some(SecretKind::Calendar),
            "smtp" => Some(SecretKind::Smtp),
            "archive" => Some(SecretKind::Archive),
            "s3" => Some(SecretKind::S3),
            "applock" => Some(SecretKind::AppLock),
            "oauth_client" => Some(SecretKind::OAuthClient),
            _ => None,
        }
    }
}

/// Identifies one secret in the OS keychain / encrypted vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretKey {
    pub account_id: AccountId,
    pub kind: SecretKind,
}

impl SecretKey {
    pub fn new(account_id: AccountId, kind: SecretKind) -> Self {
        Self { account_id, kind }
    }

    /// Stable identifier used as the keychain "user" field.
    pub fn storage_key(&self) -> String {
        format!("account-{}-{}", self.account_id, self.kind.as_str())
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct SecretString(String);

impl SecretString {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn into_inner(mut self) -> String {
        std::mem::take(&mut self.0)
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretString(***)")
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl From<String> for SecretString {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl From<&str> for SecretString {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretStatus {
    pub present: bool,
    pub backend: String,
}

/// Storage abstraction for passwords and OAuth tokens.
///
/// Implementations must never log or persist the plaintext value outside of
/// the OS-protected storage.
#[async_trait]
pub trait SecretStore: Send + Sync {
    fn backend_name(&self) -> &'static str;

    async fn set(&self, key: &SecretKey, value: &SecretString) -> Result<()>;

    async fn get(&self, key: &SecretKey) -> Result<Option<SecretString>>;

    async fn delete(&self, key: &SecretKey) -> Result<()>;

    async fn contains(&self, key: &SecretKey) -> Result<bool> {
        Ok(self.get(key).await?.is_some())
    }

    /// Best-effort health check used to fall back from keyring to the
    /// encrypted file vault when the desktop keychain is unavailable
    /// (headless Linux, locked keychain, CI).
    async fn healthcheck(&self) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_string_debug_is_redacted() {
        let secret = SecretString::new("super-secret");
        assert_eq!(format!("{secret:?}"), "SecretString(***)");
    }

    #[test]
    fn storage_key_is_stable() {
        let key = SecretKey::new(42, SecretKind::Calendar);
        assert_eq!(key.storage_key(), "account-42-calendar");
    }
}
