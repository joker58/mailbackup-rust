use std::time::Duration;

use mailbackup_core::{CoreError, Provider, Result};
use reqwest::RequestBuilder;

pub const USER_AGENT: &str = concat!("MailBackup-Rust/", env!("CARGO_PKG_VERSION"));

pub fn client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(30))
        .pool_idle_timeout(Duration::from_secs(60))
        .build()
        .map_err(|error| {
            CoreError::protocol("HTTP", format!("Не удалось создать HTTP-клиент: {error}"))
        })
}

pub fn basic(request: RequestBuilder, username: &str, password: &str) -> RequestBuilder {
    request.basic_auth(username, Some(password))
}

pub fn bearer(request: RequestBuilder, token: &str) -> RequestBuilder {
    request.bearer_auth(token)
}

/// User-facing HTTP error with provider-specific login hints.
pub fn http_error(status: reqwest::StatusCode, provider: Provider, url: &str) -> CoreError {
    let hint = CoreError::login_hint(provider);
    match status.as_u16() {
        401 | 403 => CoreError::protocol(
            "HTTP",
            format!("Сервер отклонил логин или пароль (HTTP {status}) для {url}. {hint}"),
        ),
        404 => CoreError::NotFound(format!("Ресурс не найден: {url}")),
        429 => CoreError::protocol(
            "HTTP",
            format!("Сервер ограничил частоту запросов (HTTP 429) для {url}. Повторите позже."),
        ),
        _ => CoreError::protocol("HTTP", format!("HTTP {status} для {url}")),
    }
}

pub fn join(base: &url::Url, href: &str) -> Result<url::Url> {
    base.join(href)
        .map_err(|error| CoreError::protocol("DAV", format!("Некорректная ссылка {href}: {error}")))
}
