use serde::{Deserialize, Serialize};

use mailbackup_core::{CoreError, Result};

/// One row of the account import file. The current template is:
/// `email;imap_host;imap_port;mail_password;files_password;contacts_password;calendar_password`.
/// The old five-column layout (without IMAP host/port) is still accepted.
#[derive(Debug, Clone, Default)]
pub struct ImportRow {
    pub email: String,
    pub imap_host: Option<String>,
    pub imap_port: Option<u16>,
    pub mail_password: Option<String>,
    pub files_password: Option<String>,
    pub contacts_password: Option<String>,
    pub calendar_password: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub created: usize,
    pub updated: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
    pub warning: String,
}

impl ImportReport {
    pub fn new() -> Self {
        Self {
            warning: "Файл содержал пароли открытым текстом. Удалите его и очистите корзину. \
                      Пароли сохранены только в защищённом хранилище (OS keyring или \
                      зашифрованный vault)."
                .into(),
            ..Default::default()
        }
    }
}

pub fn accounts_template() -> String {
    "\u{feff}email;imap_host;imap_port;mail_password;files_password;contacts_password;calendar_password\n".to_string()
}

pub fn restore_template() -> String {
    "\u{feff}source_email;target_email;mail_password;files_password;contacts_password;calendar_password\n"
        .to_string()
}

/// Parses a CSV/TSV file. The delimiter is auto-detected (`;` or tab).
/// Both the current seven-column template and the legacy five-column layout
/// are accepted; headers may be in any order.
pub fn parse_accounts(content: &str) -> Result<Vec<ImportRow>> {
    let lines: Vec<String> = non_empty_lines(content).collect();
    let mut rows = Vec::new();
    let Some(first) = lines.first() else {
        return Ok(rows);
    };
    let delimiter = detect_delimiter(content);
    let first_fields = split_line(first, delimiter);
    let header = looks_like_header(
        first_fields.first().map(String::as_str).unwrap_or(""),
        &first_fields,
    );
    let headers: Vec<String> = if header {
        first_fields
            .iter()
            .map(|value| normalize_header(value))
            .collect()
    } else {
        Vec::new()
    };
    for (index, line) in lines.iter().enumerate() {
        if header && index == 0 {
            continue;
        }
        let fields = split_line(line, delimiter);
        let email = if header {
            header_value(&fields, &headers, &["email", "e-mail", "mail", "address"])
        } else {
            fields.first().map(|value| value.trim().to_string())
        }
        .unwrap_or_default();
        if email.is_empty() {
            continue;
        }
        if !email.contains('@') {
            return Err(CoreError::invalid(format!(
                "Строка {}: «{email}» не похожа на адрес электронной почты",
                index + 1
            )));
        }
        let (
            imap_host,
            imap_port,
            mail_password,
            files_password,
            contacts_password,
            calendar_password,
        ) = if header {
            (
                header_value(&fields, &headers, &["imaphost", "host", "server"]),
                parse_port(header_value(&fields, &headers, &["imapport", "port"]))?,
                header_value(&fields, &headers, &["mailpassword", "mailpass"]),
                header_value(&fields, &headers, &["filespassword", "filespass"]),
                header_value(
                    &fields,
                    &headers,
                    &["contactspassword", "contactspass", "carddavpassword"],
                ),
                header_value(&fields, &headers, &["calendarpassword", "caldavpassword"]),
            )
        } else if fields.len() >= 7 {
            (
                value(&fields, 1),
                parse_port(value(&fields, 2))?,
                value(&fields, 3),
                value(&fields, 4),
                value(&fields, 5),
                value(&fields, 6),
            )
        } else {
            (
                None,
                None,
                value(&fields, 1),
                value(&fields, 2),
                value(&fields, 3),
                value(&fields, 4),
            )
        };
        rows.push(ImportRow {
            email,
            imap_host: imap_host.filter(|value| !value.trim().is_empty()),
            imap_port,
            mail_password,
            files_password,
            contacts_password,
            calendar_password,
        });
    }
    Ok(rows)
}

#[derive(Debug, Clone)]
pub struct RestoreRow {
    pub source_email: String,
    pub target_email: String,
    pub mail_password: Option<String>,
    pub files_password: Option<String>,
    pub contacts_password: Option<String>,
    pub calendar_password: Option<String>,
}

pub fn parse_restore_rows(content: &str) -> Result<Vec<RestoreRow>> {
    let mut rows = Vec::new();
    for (index, line) in non_empty_lines(content).enumerate() {
        let fields = split_line(&line, detect_delimiter(content));
        let source = fields.first().map(|value| value.trim()).unwrap_or("");
        if source.is_empty() {
            continue;
        }
        if index == 0
            && (source.to_ascii_lowercase().contains("source")
                || looks_like_header(source, &fields))
        {
            continue;
        }
        let target = fields
            .get(1)
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .unwrap_or(source);
        rows.push(RestoreRow {
            source_email: source.to_string(),
            target_email: target.to_string(),
            mail_password: value(&fields, 2),
            files_password: value(&fields, 3),
            contacts_password: value(&fields, 4),
            calendar_password: value(&fields, 5),
        });
    }
    Ok(rows)
}

fn non_empty_lines(content: &str) -> impl Iterator<Item = String> + '_ {
    content
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(|line| line.trim().to_string())
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect::<Vec<_>>()
        .into_iter()
}

fn detect_delimiter(content: &str) -> char {
    let first = content.lines().next().unwrap_or_default();
    if first.matches('\t').count() > first.matches(';').count() {
        '\t'
    } else {
        ';'
    }
}

fn looks_like_header(first_field: &str, fields: &[String]) -> bool {
    let first = first_field.trim().to_ascii_lowercase();
    if matches!(
        first.as_str(),
        "email" | "e-mail" | "mail" | "адрес" | "почта" | "address"
    ) {
        return true;
    }
    fields.iter().skip(1).any(|field| {
        let field = field.to_ascii_lowercase();
        field.contains("password")
            || field.contains("пароль")
            || field.contains("secret")
            || field.contains("imap")
    })
}

fn value(fields: &[String], index: usize) -> Option<String> {
    fields
        .get(index)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn normalize_header(value: &str) -> String {
    value
        .trim()
        .to_ascii_lowercase()
        .replace(' ', "")
        .replace('_', "")
        .replace('-', "")
}

fn header_value(fields: &[String], headers: &[String], candidates: &[&str]) -> Option<String> {
    let index = headers
        .iter()
        .position(|header| candidates.contains(&header.as_str()))?;
    value(fields, index)
}

fn parse_port(value: Option<String>) -> Result<Option<u16>> {
    let Some(value) = value else {
        return Ok(None);
    };
    value
        .parse::<u16>()
        .map(Some)
        .map_err(|_| CoreError::invalid(format!("Некорректный IMAP-порт: {value}")))
}

/// RFC 4180-ish parser supporting quoted fields and doubled quotes.
fn split_line(line: &str, delimiter: char) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            if quoted && chars.peek() == Some(&'"') {
                current.push('"');
                chars.next();
            } else {
                quoted = !quoted;
            }
        } else if ch == delimiter && !quoted {
            fields.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }
    fields.push(current);
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_semicolon_and_quotes() {
        let data = "email;mail_password;files_password;contacts_password;calendar_password\n\
                    user@yandex.ru;mail-pass;;\"con;tacts\";cal-pass\n";
        let rows = parse_accounts(data).expect("rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].email, "user@yandex.ru");
        assert_eq!(rows[0].mail_password.as_deref(), Some("mail-pass"));
        assert_eq!(rows[0].files_password, None);
        assert_eq!(rows[0].contacts_password.as_deref(), Some("con;tacts"));
        assert_eq!(rows[0].calendar_password.as_deref(), Some("cal-pass"));
    }

    #[test]
    fn parses_tabs() {
        let rows = parse_accounts("a@mail.ru\tp1\tp2\tp3\tp4\n").expect("rows");
        assert_eq!(rows[0].files_password.as_deref(), Some("p2"));
    }

    #[test]
    fn parses_current_template_with_imap_and_port() {
        let data = "\u{feff}email;imap_host;imap_port;mail_password;files_password;contacts_password;calendar_password\n\
                    user@mail.ru;imap.mail.ru;993;mail-pass;files-pass;contacts-pass;calendar-pass\n";
        let rows = parse_accounts(data).expect("rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].imap_host.as_deref(), Some("imap.mail.ru"));
        assert_eq!(rows[0].imap_port, Some(993));
        assert_eq!(rows[0].mail_password.as_deref(), Some("mail-pass"));
        assert_eq!(rows[0].calendar_password.as_deref(), Some("calendar-pass"));
    }

    #[test]
    fn parses_legacy_five_column_template() {
        let rows = parse_accounts(
            "email;mail_password;files_password;contacts_password;calendar_password\n\
             user@mail.ru;mail-pass;files-pass;contacts-pass;calendar-pass\n",
        )
        .expect("rows");
        assert_eq!(rows[0].imap_host, None);
        assert_eq!(rows[0].imap_port, None);
        assert_eq!(rows[0].mail_password.as_deref(), Some("mail-pass"));
    }

    #[test]
    fn rejects_invalid_email() {
        assert!(parse_accounts("not-an-email;x\n").is_err());
    }

    #[test]
    fn restore_rows_default_target_to_source() {
        let rows = parse_restore_rows("a@yandex.ru;;p1;;;\n").expect("rows");
        assert_eq!(rows[0].target_email, "a@yandex.ru");
        assert_eq!(rows[0].mail_password.as_deref(), Some("p1"));
    }
}
