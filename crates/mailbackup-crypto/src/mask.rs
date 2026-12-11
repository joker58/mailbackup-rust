/// Returns a fixed placeholder suitable for logs. Never include the original
/// value length — it can leak information about passwords.
pub fn mask_secret(_value: &str) -> &'static str {
    "***"
}

/// Removes `user:password@` from URLs before logging them.
pub fn mask_userinfo(url: &str) -> String {
    let Some(scheme_end) = url.find("://") else {
        return url.to_string();
    };
    let after_scheme = scheme_end + 3;
    let Some(at) = url[after_scheme..].find('@') else {
        return url.to_string();
    };
    let at = after_scheme + at;
    format!("{}://***@{}", &url[..scheme_end], &url[at + 1..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_url_credentials() {
        assert_eq!(
            mask_userinfo("https://user:pass@example.org/dav"),
            "https://***@example.org/dav"
        );
        assert_eq!(mask_userinfo("https://example.org"), "https://example.org");
    }
}
