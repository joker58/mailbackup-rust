//! Built-in Google OAuth client and build-time configuration.
//!
//! MailBackup-Rust uses a single Google "Desktop app" OAuth client so users do
//! not need to create their own Google Cloud project. The credentials are not
//! stored in the repository: they are supplied at build time through
//! `MAILBACKUP_GOOGLE_CLIENT_ID` and `MAILBACKUP_GOOGLE_CLIENT_SECRET` (for
//! example from GitHub Actions secrets/variables).
//!
//! A Desktop OAuth client is a public client. Google's installed-app flow
//! requires PKCE, and the client secret (if present) is a public client
//! parameter, not a confidential server secret. Refresh tokens are still
//! per-user and stay in the local secret vault.

use mailbackup_core::{CoreError, Result};

// Read at compile time. The runtime crate's build.rs emits
// `cargo:rerun-if-env-changed` for both variables so Cargo rebuilds GUI, CLI
// and service binaries when a build sets or changes them.
const BUILD_CLIENT_ID: Option<&str> = option_env!("MAILBACKUP_GOOGLE_CLIENT_ID");
const BUILD_CLIENT_SECRET: Option<&str> = option_env!("MAILBACKUP_GOOGLE_CLIENT_SECRET");

/// Resolved OAuth client. This type intentionally has no `Debug` impl so the
/// public client secret is not accidentally written to logs.
#[derive(Clone)]
pub struct OAuthClient {
    pub client_id: String,
    pub client_secret: Option<String>,
    /// True when the client comes from per-install settings, not from the
    /// build-time embedded developer client.
    pub is_custom: bool,
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

/// Pure resolver used by tests and by [`embedded_google_client`].
pub fn resolve_embedded_google_client(
    build_client_id: Option<&str>,
    build_client_secret: Option<&str>,
) -> OAuthClient {
    OAuthClient {
        client_id: non_empty(build_client_id).unwrap_or_default().to_string(),
        client_secret: non_empty(build_client_secret).map(str::to_string),
        is_custom: false,
    }
}

/// Built-in developer client supplied at build time. When the build did not
/// provide `MAILBACKUP_GOOGLE_CLIENT_ID`, `client_id` is empty and the UI
/// directs developers to the custom OAuth client configuration.
pub fn embedded_google_client() -> OAuthClient {
    resolve_embedded_google_client(BUILD_CLIENT_ID, BUILD_CLIENT_SECRET)
}

/// True when the current binary was built with the built-in developer client.
pub fn builtin_google_client_configured() -> bool {
    !embedded_google_client().client_id.is_empty()
}

/// A per-install custom client configured by the user (legacy/advanced flow).
pub fn custom_google_client(
    client_id: impl Into<String>,
    client_secret: Option<String>,
) -> Result<OAuthClient> {
    let client_id = client_id.into().trim().to_string();
    if client_id.is_empty() {
        return Err(CoreError::config("Не задан Google OAuth Client ID."));
    }
    Ok(OAuthClient {
        client_id,
        client_secret: non_empty(client_secret.as_deref()).map(str::to_string),
        is_custom: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolver_uses_build_values() {
        let client = resolve_embedded_google_client(
            Some("built.apps.googleusercontent.com"),
            Some("built-secret"),
        );
        assert_eq!(client.client_id, "built.apps.googleusercontent.com");
        assert_eq!(client.client_secret.as_deref(), Some("built-secret"));
        assert!(!client.is_custom);
    }

    #[test]
    fn resolver_is_empty_without_build_values() {
        let client = resolve_embedded_google_client(Some("  "), None);
        assert!(client.client_id.is_empty());
        assert!(client.client_secret.is_none());
        assert!(!client.is_custom);
    }

    #[test]
    fn bundled_client_uses_only_build_time_values() {
        let client = embedded_google_client();
        assert!(!client.is_custom);
        if !client.client_id.is_empty() {
            assert!(client.client_id.ends_with(".apps.googleusercontent.com"));
        }
    }

    #[test]
    fn custom_client_is_marked_and_validates_id() {
        let client = custom_google_client("custom-id", Some("secret".into())).expect("client");
        assert_eq!(client.client_id, "custom-id");
        assert_eq!(client.client_secret.as_deref(), Some("secret"));
        assert!(client.is_custom);
        assert!(custom_google_client("  ", None).is_err());
    }
}
