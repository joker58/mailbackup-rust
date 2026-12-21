//! Google OAuth 2.0 for Gmail IMAP (installed-app loopback flow with PKCE).
//!
//! The default OAuth client is embedded in the application. A per-install
//! custom client can still override it for migration/advanced use. Each Gmail
//! account stores its own refresh token in the existing `mail` secret slot;
//! access tokens are short-lived and are obtained on demand before opening an
//! IMAP session.

use std::collections::HashMap;
use std::time::Duration;

use mailbackup_core::{CoreError, Result};
use reqwest::Url;
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const GOOGLE_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const GOOGLE_IMAP_SCOPE: &str = "openid email https://mail.google.com/";
const CALLBACK_TIMEOUT: Duration = Duration::from_secs(300);

// Deliberately no `Debug`: this struct can contain access, refresh and ID
// tokens which must never be written to logs.
#[derive(Deserialize)]
pub struct TokenResponse {
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub id_token: Option<String>,
    #[serde(default)]
    pub expires_in: Option<u64>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub error_description: Option<String>,
}

/// Generates a high-entropy PKCE `code_verifier` (43–128 unreserved chars).
pub fn generate_code_verifier() -> String {
    use base64::Engine;
    use rand::RngCore;

    let mut bytes = [0_u8; 48];
    let mut rng = rand::rngs::OsRng;
    rng.fill_bytes(&mut bytes);
    // Base64URL without padding yields 64 unreserved characters.
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// PKCE S256 code challenge: base64url(SHA-256(verifier)).
pub fn code_challenge_s256(verifier: &str) -> String {
    use base64::Engine;
    use sha2::{Digest, Sha256};

    let digest = Sha256::digest(verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest)
}

/// Reads the `email` claim from an ID token returned directly by Google's
/// token endpoint over TLS. The signature is not re-verified here because the
/// token was received from Google in response to our own code exchange.
pub fn email_from_id_token(id_token: &str) -> Option<String> {
    use base64::Engine;
    let payload = id_token.split('.').nth(1)?;
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .ok()?;
    let claims: serde_json::Value = serde_json::from_slice(&decoded).ok()?;
    claims
        .get("email")
        .and_then(|value| value.as_str())
        .map(str::to_string)
}

/// Client credentials parsed from a Google `client_secret_*.json` file for a
/// "Desktop app" OAuth client. The struct intentionally has no `Debug` impl so
/// the client secret cannot be accidentally logged.
pub struct GoogleOAuthClient {
    pub client_id: String,
    pub client_secret: String,
    pub project_id: Option<String>,
}

/// Parses the JSON downloaded from Google Cloud Console ("Desktop app" OAuth
/// client). Web-application clients are rejected: the loopback flow used here
/// is the installed-app flow.
pub fn parse_client_json(content: &str) -> Result<GoogleOAuthClient> {
    let value: serde_json::Value = serde_json::from_str(content).map_err(|_| {
        CoreError::invalid("Файл не является корректным JSON OAuth-клиента Google.")
    })?;
    let Some(installed) = value.get("installed") else {
        if value.get("web").is_some() {
            return Err(CoreError::invalid(
                "Файл содержит OAuth-клиент типа Web application. Создайте OAuth Client ID типа «Desktop app» и загрузите его JSON.",
            ));
        }
        return Err(CoreError::invalid(
            "В JSON нет раздела «installed». Выберите файл client_secret_*.json, скачанный для OAuth Client ID типа «Desktop app».",
        ));
    };
    let field = |name: &str, label: &str| -> Result<String> {
        installed
            .get(name)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .ok_or_else(|| {
                CoreError::invalid(format!(
                    "В JSON OAuth-клиента отсутствует поле «{name}» ({label})."
                ))
            })
    };
    let client_id = field("client_id", "Client ID")?;
    let client_secret = field("client_secret", "Client Secret")?;
    let project_id = installed
        .get("project_id")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    Ok(GoogleOAuthClient {
        client_id,
        client_secret,
        project_id,
    })
}

/// Builds the Google authorization URL for an installed application using a
/// loopback redirect URI and a per-request CSRF `state` value.
pub fn authorization_url(
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    code_challenge: &str,
    email: &str,
) -> Result<String> {
    let mut url = Url::parse(GOOGLE_AUTH_URL)
        .map_err(|error| CoreError::internal(format!("OAuth URL: {error}")))?;
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", GOOGLE_IMAP_SCOPE)
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent")
        .append_pair("code_challenge", code_challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("include_granted_scopes", "true")
        .append_pair("login_hint", email)
        .append_pair("state", state);
    Ok(url.to_string())
}

fn token_error(response: &TokenResponse, status: reqwest::StatusCode) -> CoreError {
    if let Some(code) = response.error.as_deref() {
        let description = response
            .error_description
            .as_deref()
            .unwrap_or_default()
            .replace(['\r', '\n', '\t'], " ");
        let description: String = description.chars().take(300).collect();
        let hint = match code {
            "invalid_grant" => {
                "Требуется повторный вход через Google: токен истёк или был отозван."
            }
            "invalid_client" => {
                "Проверьте OAuth Client ID и Client Secret в настройках MailBackup-Rust."
            }
            "redirect_uri_mismatch" => {
                "Тип OAuth-клиента в Google Cloud должен быть «Desktop app»."
            }
            "access_denied" => "Доступ к Gmail не был предоставлен.",
            _ => "Проверьте настройки OAuth в Google Cloud и повторите вход.",
        };
        return CoreError::protocol("OAuth", format!("Google: {code}: {description}. {hint}"));
    }
    CoreError::protocol(
        "OAuth",
        format!("Google token endpoint вернул HTTP {status}. Повторите попытку."),
    )
}

async fn token_request(form: &[(&str, &str)]) -> Result<TokenResponse> {
    let response = reqwest::Client::new()
        .post(GOOGLE_TOKEN_URL)
        .form(form)
        .send()
        .await
        .map_err(|error| {
            CoreError::protocol(
                "OAuth",
                format!("Не удалось связаться с Google (token endpoint): {error}"),
            )
        })?;
    let status = response.status();
    let body = response.text().await.map_err(|error| {
        CoreError::protocol(
            "OAuth",
            format!("Не удалось прочитать ответ Google (token endpoint): {error}"),
        )
    })?;
    let parsed: TokenResponse = serde_json::from_str(&body).map_err(|_| {
        CoreError::protocol(
            "OAuth",
            format!("Google token endpoint вернул неожиданный ответ (HTTP {status})."),
        )
    })?;
    if !status.is_success() || parsed.error.is_some() {
        return Err(token_error(&parsed, status));
    }
    Ok(parsed)
}

/// Builds the authorization-code exchange form with PKCE and an optional
/// public client secret.
fn exchange_form<'a>(
    client_id: &'a str,
    client_secret: Option<&'a str>,
    code: &'a str,
    code_verifier: &'a str,
    redirect_uri: &'a str,
) -> Vec<(&'a str, &'a str)> {
    let mut form = vec![
        ("client_id", client_id),
        ("code", code),
        ("code_verifier", code_verifier),
        ("grant_type", "authorization_code"),
        ("redirect_uri", redirect_uri),
    ];
    if let Some(client_secret) = client_secret
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        form.push(("client_secret", client_secret));
    }
    form
}

/// Builds the refresh-token form with an optional public client secret.
fn refresh_form<'a>(
    client_id: &'a str,
    client_secret: Option<&'a str>,
    refresh_token: &'a str,
) -> Vec<(&'a str, &'a str)> {
    let mut form = vec![
        ("client_id", client_id),
        ("refresh_token", refresh_token),
        ("grant_type", "refresh_token"),
    ];
    if let Some(client_secret) = client_secret
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        form.push(("client_secret", client_secret));
    }
    form
}

/// Exchanges a one-time authorization code for tokens.
pub async fn exchange_code(
    client_id: &str,
    client_secret: Option<&str>,
    code: &str,
    code_verifier: &str,
    redirect_uri: &str,
) -> Result<TokenResponse> {
    let form = exchange_form(client_id, client_secret, code, code_verifier, redirect_uri);
    let response = token_request(&form).await?;
    if response.access_token.is_empty() {
        return Err(CoreError::protocol(
            "OAuth",
            "Google не вернул access token. Повторите вход.",
        ));
    }
    Ok(response)
}

/// Obtains a short-lived access token from a stored refresh token.
pub async fn refresh_access_token(
    client_id: &str,
    client_secret: Option<&str>,
    refresh_token: &str,
) -> Result<String> {
    let form = refresh_form(client_id, client_secret, refresh_token);
    let response = token_request(&form).await?;
    if response.access_token.is_empty() {
        return Err(CoreError::protocol(
            "OAuth",
            "Google не вернул access token. Повторите вход через Google.",
        ));
    }
    Ok(response.access_token)
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

async fn write_response(
    stream: &mut tokio::net::TcpStream,
    status: &str,
    title: &str,
    message: &str,
) {
    let title = escape_html(title);
    let message = escape_html(message);
    let html = format!(
        "<!doctype html><html lang=\"ru\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>{title}</title></head>\
         <body style=\"font-family:system-ui,Segoe UI,Arial,sans-serif;margin:3rem auto;max-width:40rem;padding:0 1rem;color:#1f2933\">\
         <h1>{title}</h1><p>{message}</p></body></html>"
    );
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
        html.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

/// Parses the OAuth callback request target (`/?code=...&state=...`).
fn callback_params(target: &str) -> Option<HashMap<String, String>> {
    if !target.starts_with('/') {
        return None;
    }
    let url = Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    if url.path() != "/" {
        return None;
    }
    let params: HashMap<String, String> = url.query_pairs().into_owned().collect();
    if params.is_empty() {
        None
    } else {
        Some(params)
    }
}

/// Runs the installed-app loopback flow: starts a local HTTP listener, calls
/// `open_browser` with the Google authorization URL, waits for the redirect and
/// exchanges the returned code. The listener is stopped when this function
/// returns.
pub async fn authorize_google<F>(
    client_id: &str,
    client_secret: Option<&str>,
    email: &str,
    open_browser: F,
) -> Result<TokenResponse>
where
    F: FnOnce(&str) -> std::result::Result<(), String>,
{
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.map_err(|error| {
        CoreError::protocol(
            "OAuth",
            format!("Не удалось открыть локальный порт для входа Google: {error}"),
        )
    })?;
    let port = listener
        .local_addr()
        .map_err(|error| {
            CoreError::protocol(
                "OAuth",
                format!("Не удалось определить локальный порт для входа Google: {error}"),
            )
        })?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}");
    let state = uuid::Uuid::new_v4().to_string();
    let code_verifier = generate_code_verifier();
    let code_challenge = code_challenge_s256(&code_verifier);
    let auth_url = authorization_url(client_id, &redirect_uri, &state, &code_challenge, email)?;
    open_browser(&auth_url).map_err(|error| {
        CoreError::config(format!(
            "Не удалось открыть браузер для входа через Google: {error}"
        ))
    })?;

    let deadline = tokio::time::Instant::now() + CALLBACK_TIMEOUT;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(CoreError::protocol(
                "OAuth",
                "Вход через Google не завершён за 5 минут. Повторите попытку.",
            ));
        }
        let (mut stream, _) = match tokio::time::timeout(remaining, listener.accept()).await {
            Ok(Ok(pair)) => pair,
            Ok(Err(error)) => {
                return Err(CoreError::protocol(
                    "OAuth",
                    format!("Ошибка локального HTTP-сервера входа Google: {error}"),
                ));
            }
            Err(_) => {
                return Err(CoreError::protocol(
                    "OAuth",
                    "Вход через Google не завершён за 5 минут. Повторите попытку.",
                ));
            }
        };
        let mut buffer = vec![0u8; 8192];
        let read = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut buffer)).await;
        let Ok(Ok(bytes)) = read else {
            continue;
        };
        if bytes == 0 {
            continue;
        }
        let request = String::from_utf8_lossy(&buffer[..bytes]);
        let Some(target) = request
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
        else {
            continue;
        };
        let Some(params) = callback_params(target) else {
            write_response(
                &mut stream,
                "404 Not Found",
                "Not found",
                "Это не страница входа Google. Закройте вкладку.",
            )
            .await;
            continue;
        };
        if params.get("state").map(String::as_str) != Some(state.as_str()) {
            write_response(
                &mut stream,
                "400 Bad Request",
                "Неверный запрос",
                "Параметр state не совпадает. Закройте вкладку и повторите вход в MailBackup-Rust.",
            )
            .await;
            continue;
        }
        if let Some(error) = params.get("error") {
            write_response(
                &mut stream,
                "400 Bad Request",
                "Вход не выполнен",
                "Google отклонил вход. Вернитесь в MailBackup-Rust и повторите попытку.",
            )
            .await;
            return Err(CoreError::protocol(
                "OAuth",
                format!("Google отклонил вход: {error}"),
            ));
        }
        let Some(code) = params.get("code") else {
            write_response(
                &mut stream,
                "400 Bad Request",
                "Вход не выполнен",
                "Google не вернул код авторизации. Повторите вход в MailBackup-Rust.",
            )
            .await;
            continue;
        };
        return match exchange_code(
            client_id,
            client_secret,
            code,
            &code_verifier,
            &redirect_uri,
        )
        .await
        {
            Ok(tokens) => {
                write_response(
                    &mut stream,
                    "200 OK",
                    "Вход выполнен",
                    "Можно закрыть эту вкладку и вернуться в MailBackup-Rust.",
                )
                .await;
                Ok(tokens)
            }
            Err(error) => {
                write_response(
                    &mut stream,
                    "400 Bad Request",
                    "Не удалось завершить вход",
                    "Вернитесь в MailBackup-Rust и повторите попытку.",
                )
                .await;
                Err(error)
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authorization_url_contains_required_parameters() {
        let url = authorization_url(
            "client-id.apps.googleusercontent.com",
            "http://127.0.0.1:43210",
            "state-value",
            "challenge-value",
            "user@gmail.com",
        )
        .expect("url");
        let parsed = Url::parse(&url).expect("parse");
        let params: HashMap<String, String> = parsed.query_pairs().into_owned().collect();
        assert_eq!(
            params.get("client_id").map(String::as_str),
            Some("client-id.apps.googleusercontent.com")
        );
        assert_eq!(
            params.get("redirect_uri").map(String::as_str),
            Some("http://127.0.0.1:43210")
        );
        assert_eq!(
            params.get("response_type").map(String::as_str),
            Some("code")
        );
        assert_eq!(
            params.get("scope").map(String::as_str),
            Some("openid email https://mail.google.com/")
        );
        assert_eq!(
            params.get("access_type").map(String::as_str),
            Some("offline")
        );
        assert_eq!(params.get("prompt").map(String::as_str), Some("consent"));
        assert_eq!(
            params.get("code_challenge").map(String::as_str),
            Some("challenge-value")
        );
        assert_eq!(
            params.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        assert_eq!(params.get("state").map(String::as_str), Some("state-value"));
        assert_eq!(
            params.get("login_hint").map(String::as_str),
            Some("user@gmail.com")
        );
    }

    #[test]
    fn pkce_challenge_matches_rfc7636_vector() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            code_challenge_s256(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn generated_code_verifier_is_valid_and_unique() {
        let first = generate_code_verifier();
        let second = generate_code_verifier();
        assert!(!first.is_empty());
        assert!((43..=128).contains(&first.len()));
        assert_ne!(first, second);
        assert!(first
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | '_' | '~')));
    }

    #[test]
    fn exchange_form_always_contains_pkce_verifier() {
        let form = exchange_form(
            "client-id",
            None,
            "auth-code",
            "verifier",
            "http://127.0.0.1:1234",
        );
        assert!(form.contains(&("code_verifier", "verifier")));
        assert!(!form.iter().any(|(name, _)| *name == "client_secret"));
    }

    #[test]
    fn exchange_and_refresh_forms_add_optional_public_secret() {
        let exchange = exchange_form(
            "client-id",
            Some("public-client-secret"),
            "auth-code",
            "verifier",
            "http://127.0.0.1:1234",
        );
        assert!(exchange.contains(&("client_secret", "public-client-secret")));
        let refresh = refresh_form("client-id", Some("public-client-secret"), "refresh-token");
        assert!(refresh.contains(&("client_secret", "public-client-secret")));
        assert!(refresh.contains(&("grant_type", "refresh_token")));
    }

    #[test]
    fn callback_params_are_extracted_only_from_root() {
        let params = callback_params("/?code=abc%2Fdef&state=xyz").expect("params");
        assert_eq!(params.get("code").map(String::as_str), Some("abc/def"));
        assert_eq!(params.get("state").map(String::as_str), Some("xyz"));
        assert!(callback_params("/favicon.ico").is_none());
        assert!(callback_params("/").is_none());
        assert!(callback_params("https://evil.example/?code=abc").is_none());
    }

    #[test]
    fn html_is_escaped() {
        assert_eq!(
            escape_html("<script>&\"'\""),
            "&lt;script&gt;&amp;&quot;'&quot;"
        );
    }

    #[test]
    fn id_token_email_is_decoded() {
        use base64::Engine;
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(br#"{"email":"user@gmail.com","sub":"123"}"#);
        let token = format!("header.{payload}.signature");
        assert_eq!(
            email_from_id_token(&token).as_deref(),
            Some("user@gmail.com")
        );
        assert!(email_from_id_token("not-a-jwt").is_none());
    }

    #[test]
    fn parses_desktop_client_json() {
        let content = r#"{
            "installed": {
                "client_id": "123-abc.apps.googleusercontent.com",
                "project_id": "mailbackup-test",
                "auth_uri": "https://accounts.google.com/o/oauth2/auth",
                "token_uri": "https://oauth2.googleapis.com/token",
                "client_secret": "s3cr3t",
                "redirect_uris": ["http://localhost"]
            }
        }"#;
        let client = parse_client_json(content).expect("client");
        assert_eq!(client.client_id, "123-abc.apps.googleusercontent.com");
        assert_eq!(client.client_secret, "s3cr3t");
        assert_eq!(client.project_id.as_deref(), Some("mailbackup-test"));
    }

    #[test]
    fn rejects_web_client_json() {
        let content = r#"{
            "web": { "client_id": "id", "client_secret": "secret" }
        }"#;
        let error = parse_client_json(content).err().expect("error");
        assert!(error.to_string().contains("Desktop app"));
    }

    #[test]
    fn rejects_client_json_without_secret() {
        let content = r#"{
            "installed": { "client_id": "id" }
        }"#;
        let error = parse_client_json(content).err().expect("error");
        assert!(error.to_string().contains("client_secret"));
    }
}
