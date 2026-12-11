use mailbackup_core::{CoreError, Result};

/// Unfolds RFC 5545 / RFC 6350 continuation lines (a leading space or tab
/// continues the previous line).
pub fn unfold(data: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in data.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
        if raw.starts_with(' ') || raw.starts_with('\t') {
            if let Some(last) = lines.last_mut() {
                last.push_str(&raw[1..]);
                continue;
            }
        }
        if !raw.is_empty() {
            lines.push(raw.to_string());
        }
    }
    lines
}

/// Case-insensitive property lookup, ignoring parameters (`UID;x=y:value`).
pub fn property(data: &str, name: &str) -> Option<String> {
    for line in unfold(data) {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.split(';').next().unwrap_or(key).trim();
        if key.eq_ignore_ascii_case(name) {
            return Some(value.trim().to_string());
        }
    }
    None
}

pub fn extract_uid(data: &str) -> Option<String> {
    property(data, "UID").filter(|value| !value.is_empty())
}

pub fn validate_ics(data: &str) -> Result<()> {
    let upper = data.to_ascii_uppercase();
    if !upper.contains("BEGIN:VCALENDAR") {
        return Err(CoreError::protocol(
            "CalDAV",
            "Файл не является iCalendar-объектом (нет BEGIN:VCALENDAR)",
        ));
    }
    if !upper.contains("BEGIN:VEVENT") && !upper.contains("BEGIN:VTODO") {
        return Err(CoreError::protocol(
            "CalDAV",
            "В iCalendar-объекте нет VEVENT/VTODO",
        ));
    }
    Ok(())
}

pub fn validate_vcf(data: &str) -> Result<()> {
    if !data.to_ascii_uppercase().contains("BEGIN:VCARD") {
        return Err(CoreError::protocol(
            "CardDAV",
            "Файл не является vCard-объектом (нет BEGIN:VCARD)",
        ));
    }
    Ok(())
}

pub fn ics_summary(data: &str) -> Option<String> {
    property(data, "SUMMARY")
}

pub fn vcard_display_name(data: &str) -> Option<String> {
    property(data, "FN").or_else(|| property(data, "N"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICS: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:event-1@example\r\nSUMMARY:Встреча\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    const VCF: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:contact-1\r\nFN:Иван\r\nEND:VCARD\r\n";

    #[test]
    fn extracts_folded_uid() {
        let folded = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:abc\n 123\nEND:VEVENT\nEND:VCALENDAR";
        assert_eq!(extract_uid(folded).as_deref(), Some("abc123"));
    }

    #[test]
    fn parses_ics_and_vcf() {
        assert_eq!(extract_uid(ICS).as_deref(), Some("event-1@example"));
        assert!(validate_ics(ICS).is_ok());
        assert_eq!(ics_summary(ICS).as_deref(), Some("Встреча"));
        assert_eq!(extract_uid(VCF).as_deref(), Some("contact-1"));
        assert!(validate_vcf(VCF).is_ok());
        assert_eq!(vcard_display_name(VCF).as_deref(), Some("Иван"));
    }

    #[test]
    fn rejects_wrong_payloads() {
        assert!(validate_ics("hello").is_err());
        assert!(validate_vcf("hello").is_err());
    }
}
