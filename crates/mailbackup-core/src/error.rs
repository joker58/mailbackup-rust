use thiserror::Error;

/// Result alias used across the domain and application layers.
pub type Result<T> = std::result::Result<T, CoreError>;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("Ошибка конфигурации: {0}")]
    Config(String),

    #[error("Неверные входные данные: {0}")]
    InvalidInput(String),

    #[error("Не найдено: {0}")]
    NotFound(String),

    #[error("Операция отменена пользователем")]
    Cancelled,

    #[error("Ошибка протокола {protocol}: {message}")]
    Protocol {
        protocol: &'static str,
        message: String,
    },

    #[error("Ошибка хранилища: {0}")]
    Storage(String),

    #[error("Ошибка секретов: {0}")]
    Secret(String),

    #[error("Ошибка ввода-вывода: {0}")]
    Io(#[from] std::io::Error),

    #[error("Ошибка сериализации: {0}")]
    Serde(#[from] serde_json::Error),

    #[error("Ошибка базы данных: {0}")]
    Database(String),

    #[error("Внутренняя ошибка: {0}")]
    Internal(String),

    #[error("{0}")]
    Other(String),
}

impl CoreError {
    pub fn protocol(protocol: &'static str, message: impl Into<String>) -> Self {
        Self::Protocol {
            protocol,
            message: message.into(),
        }
    }

    pub fn config(message: impl Into<String>) -> Self {
        Self::Config(message.into())
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::InvalidInput(message.into())
    }

    pub fn storage(message: impl Into<String>) -> Self {
        Self::Storage(message.into())
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::Internal(message.into())
    }

    pub fn database(message: impl Into<String>) -> Self {
        Self::Database(message.into())
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::NotFound(message.into())
    }

    pub fn secret(message: impl Into<String>) -> Self {
        Self::Secret(message.into())
    }

    pub fn is_cancelled(&self) -> bool {
        matches!(self, CoreError::Cancelled)
    }

    /// Human-readable hint for the most common Yandex/Mail.ru login problems.
    pub fn login_hint(provider: crate::model::Provider) -> &'static str {
        match provider {
            crate::model::Provider::Yandex => {
                "Проверьте, что в Яндекс 360 включён IMAP и используется пароль приложения \
                 (id.yandex.ru → Безопасность → Пароли приложений), а не основной пароль."
            }
            crate::model::Provider::MailRu => {
                "Проверьте, что в настройках Mail.ru включён доступ по IMAP и используется \
                 пароль для внешнего приложения, а не основной пароль."
            }
            crate::model::Provider::Gmail => {
                "Gmail требует OAuth 2.0 или пароль приложения; основной пароль не подходит. \
                 Для входа через Google выберите OAuth 2.0 в настройках ящика и включите IMAP \
                 в Gmail → Настройки → «Пересылка и POP/IMAP»."
            }
            crate::model::Provider::Outlook => {
                "Outlook/Microsoft 365 обычно требует OAuth 2.0 или пароль приложения; \
                 обычная Basic-аутентификация может быть отключена."
            }
            crate::model::Provider::ICloud => {
                "iCloud требует отдельный пароль приложения, созданный для почты."
            }
            _ => "Проверьте адрес сервера, порт, тип шифрования и пароль приложения.",
        }
    }
}

impl From<String> for CoreError {
    fn from(value: String) -> Self {
        CoreError::Other(value)
    }
}

impl From<&str> for CoreError {
    fn from(value: &str) -> Self {
        CoreError::Other(value.to_string())
    }
}

#[cfg(feature = "http")]
impl From<reqwest::Error> for CoreError {
    fn from(value: reqwest::Error) -> Self {
        CoreError::Protocol {
            protocol: "HTTP",
            message: value.to_string(),
        }
    }
}

#[cfg(feature = "http")]
impl From<url::ParseError> for CoreError {
    fn from(value: url::ParseError) -> Self {
        CoreError::InvalidInput(format!("Некорректный URL: {value}"))
    }
}
