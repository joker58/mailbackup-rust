//! Filesystem-safe, deterministic names for the open archive layout.
//!
//! The archive must be readable without the application, so names stay close
//! to the original subject / path. At the same time they must be valid on
//! Windows, macOS and Linux, must not escape the archive root and must be
//! stable between runs (otherwise incremental backups would duplicate files).

const WINDOWS_RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

pub fn truncate_chars(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_string();
    }
    value.chars().take(max_chars).collect()
}

fn is_reserved(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim()
        .to_ascii_uppercase();
    WINDOWS_RESERVED.contains(&stem.as_str())
}

fn is_invalid_char(ch: char) -> bool {
    ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
}

/// Readable subject → file-name slug. Unicode letters (Cyrillic included) are
/// preserved; only characters forbidden by Windows and path separators are
/// replaced. The result is limited by characters, not bytes.
pub fn slugify(value: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(value.len().min(max_chars * 2));
    let mut last_was_sep = false;
    for ch in value.chars() {
        if ch.is_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            out.push(ch);
            last_was_sep = false;
        } else if ch.is_whitespace() || is_invalid_char(ch) {
            if !last_was_sep && !out.is_empty() {
                out.push('_');
                last_was_sep = true;
            }
        }
        if out.chars().count() >= max_chars {
            break;
        }
    }
    let trimmed = out
        .trim_matches(|ch| matches!(ch, '.' | '_' | '-'))
        .to_string();
    let result = if trimmed.is_empty() {
        "no_subject".to_string()
    } else {
        trimmed
    };
    let result = truncate_chars(&result, max_chars.max(1));
    if is_reserved(&result) {
        format!("_{result}")
    } else {
        result
    }
}

/// Sanitize one path component while preserving readable spaces and Unicode.
pub fn safe_segment(value: &str, max_chars: usize) -> String {
    let trimmed = value.trim().trim_end_matches(['.', ' ']);
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return "_".to_string();
    }
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        out.push(if is_invalid_char(ch) { '_' } else { ch });
    }
    let out = out.trim_end_matches(['.', ' ']).to_string();
    let out = if out.is_empty() { "_".into() } else { out };
    let out = truncate_chars(&out, max_chars.max(1));
    if is_reserved(&out) {
        format!("_{out}")
    } else {
        out
    }
}

/// Sanitize a remote relative path (`a/b/c.txt`), preventing traversal and
/// absolute paths. Empty components are dropped; the result never starts with
/// `/` or a drive letter.
pub fn safe_relative_path(value: &str, max_segments: usize) -> String {
    let mut parts: Vec<String> = Vec::new();
    for segment in value.split(['/', '\\']) {
        let segment = segment.trim();
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            continue;
        }
        parts.push(safe_segment(segment, 120));
        if parts.len() >= max_segments.max(1) {
            break;
        }
    }
    parts.join("/")
}

/// `<archive>/<account-dir>/` — derived from the e-mail address.
pub fn account_dir_name(email: &str) -> String {
    let email = email.trim().to_ascii_lowercase();
    let mut out = String::with_capacity(email.len());
    for ch in email.chars() {
        if ch.is_alphanumeric() || matches!(ch, '@' | '.' | '-' | '_' | '+') {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    let out = out.trim_matches(['.', ' ']).to_string();
    let out = truncate_chars(&out, 120);
    if out.is_empty() || out == "." || out == ".." {
        "account".into()
    } else if is_reserved(&out) {
        format!("_{out}")
    } else {
        out
    }
}

pub fn mail_path(folder: &str, uid: u32, subject: Option<&str>) -> String {
    let folder_path = safe_relative_path(folder, 32);
    let folder_path = if folder_path.is_empty() {
        "INBOX".to_string()
    } else {
        folder_path
    };
    let slug = slugify(subject.unwrap_or_default(), 60);
    format!("mail/{folder_path}/{uid}_{slug}.eml")
}

pub fn contact_path(uid: &str) -> String {
    format!("contacts/{}.vcf", safe_segment(uid, 80))
}

pub fn calendar_path(calendar: &str, uid: &str) -> String {
    let calendar = safe_segment(calendar, 80);
    format!("calendar/{calendar}/{}.ics", safe_segment(uid, 80))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subject_slug_keeps_cyrillic_and_removes_separators() {
        let slug = slugify("Привет / мир: отчёт №1", 60);
        assert!(slug.contains("Привет"));
        assert!(!slug.contains('/'));
        assert!(!slug.contains(':'));
    }

    #[test]
    fn path_traversal_is_removed() {
        assert_eq!(safe_relative_path("../../etc/passwd", 32), "etc/passwd");
        assert_eq!(
            safe_relative_path("C:\\Windows\\system32", 32),
            "C_/Windows/system32"
        );
        assert_eq!(safe_relative_path("/", 32), "");
    }

    #[test]
    fn windows_reserved_names_are_prefixed() {
        assert_eq!(safe_segment("CON", 80), "_CON");
        assert_eq!(safe_segment("con.txt", 80), "_con.txt");
    }

    #[test]
    fn mail_path_is_stable_and_safe() {
        assert_eq!(
            mail_path("INBOX/Отчёты", 42, Some("Тест")),
            "mail/INBOX/Отчёты/42_Тест.eml"
        );
        assert_eq!(mail_path("", 1, None), "mail/INBOX/1_no_subject.eml");
    }

    #[test]
    fn account_dir_is_lowercase_and_safe() {
        assert_eq!(account_dir_name("User@Yandex.RU"), "user@yandex.ru");
        assert_eq!(account_dir_name("../evil"), "_evil");
    }

    #[test]
    fn long_subject_is_truncated_by_chars() {
        let slug = slugify(&"ж".repeat(200), 20);
        assert_eq!(slug.chars().count(), 20);
    }
}
