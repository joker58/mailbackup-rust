use async_trait::async_trait;
use lettre::message::{header::ContentType, Mailbox, MultiPart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use mailbackup_core::{CoreError, Notifier, Result, SmtpConfig, SmtpTls};

/// SMTP notifier. The password is supplied by the caller (from the secret
/// store) and is never serialized into the settings table.
pub struct SmtpNotifier {
    config: SmtpConfig,
    password: String,
}

impl SmtpNotifier {
    pub fn new(config: SmtpConfig, password: String) -> Self {
        Self { config, password }
    }

    fn transport(&self) -> Result<AsyncSmtpTransport<Tokio1Executor>> {
        let params = TlsParameters::new(self.config.host.clone())
            .map_err(|error| CoreError::config(format!("SMTP TLS: {error}")))?;
        let tls = match self.config.tls {
            SmtpTls::Implicit => Tls::Wrapper(params),
            SmtpTls::StartTls => Tls::Required(params),
            SmtpTls::None => Tls::None,
        };
        let builder = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&self.config.host)
            .port(self.config.port)
            .tls(tls);
        let builder = if self.config.username.trim().is_empty() {
            builder
        } else {
            builder.credentials(Credentials::new(
                self.config.username.clone(),
                self.password.clone(),
            ))
        };
        Ok(builder.build())
    }

    async fn send(&self, subject: &str, plain: &str, html: Option<&str>) -> Result<()> {
        if !self.config.enabled {
            return Ok(());
        }
        if self.config.host.trim().is_empty()
            || self.config.from.trim().is_empty()
            || self.config.to.trim().is_empty()
        {
            return Err(CoreError::config("SMTP включён, но не заданы host/from/to"));
        }
        let from: Mailbox = self.config.from.parse().map_err(|error| {
            CoreError::config(format!("Некорректный адрес отправителя: {error}"))
        })?;
        let to: Mailbox = self.config.to.parse().map_err(|error| {
            CoreError::config(format!("Некорректный адрес получателя: {error}"))
        })?;
        let builder = Message::builder().from(from).to(to).subject(subject);
        let email = match html {
            Some(html) => builder
                .multipart(MultiPart::alternative_plain_html(
                    plain.to_string(),
                    html.to_string(),
                ))
                .map_err(|error| CoreError::Other(format!("SMTP message: {error}")))?,
            None => builder
                .header(ContentType::TEXT_PLAIN)
                .body(plain.to_string())
                .map_err(|error| CoreError::Other(format!("SMTP message: {error}")))?,
        };
        self.transport()?
            .send(email)
            .await
            .map_err(|error| CoreError::Other(format!("SMTP send: {error}")))?;
        Ok(())
    }
}

#[async_trait]
impl Notifier for SmtpNotifier {
    async fn notify(&self, subject: &str, body: &str) -> Result<()> {
        self.send(subject, body, None).await
    }

    async fn notify_html(&self, subject: &str, plain: &str, html: &str) -> Result<()> {
        self.send(subject, plain, Some(html)).await
    }
}
