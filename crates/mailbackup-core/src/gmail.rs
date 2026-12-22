//! Gmail-specific folder ordering and duplicate-folder classification.
//!
//! Gmail exposes the same message in several IMAP mailboxes: INBOX, All Mail,
//! Important, Starred and every label. Those copies have different UIDs, so
//! the archive must pick one canonical folder deterministically and record the
//! other folders as membership metadata instead of storing the message again.

/// Deterministic priority used both when syncing folders and when migrating
/// existing duplicate archive items. Lower values are processed first and win
/// as the canonical copy.
///
/// 0 — INBOX
/// 1 — user folders / labels (not below `[Gmail]/`)
/// 2 — other Gmail system folders (Sent, Drafts, Spam, Trash, ...)
/// 3 — virtual duplicate folders (All Mail, Important, Starred)
pub fn gmail_folder_priority(scope: &str) -> u8 {
    if scope.eq_ignore_ascii_case("INBOX") {
        return 0;
    }
    if !scope.starts_with("[Gmail]/") {
        return 1;
    }
    if is_gmail_duplicate_virtual_folder(scope) {
        return 3;
    }
    2
}

/// Whether this Gmail folder is one of the virtual views that only mirrors
/// messages available in other mailboxes/labels.
pub fn is_gmail_duplicate_virtual_folder(scope: &str) -> bool {
    if !scope.starts_with("[Gmail]/") {
        return false;
    }
    // Russian Gmail names in IMAP modified UTF-7, plus common English names.
    matches!(
        scope,
        "[Gmail]/&BBIEMAQ2BD0EPgQ1-"
            | "[Gmail]/&BBIEQQRP- &BD8EPgRHBEIEMA-"
            | "[Gmail]/&BB8EPgQ8BDUERwQ1BD0EPQRLBDU-"
    ) || scope.eq_ignore_ascii_case("[Gmail]/All Mail")
        || scope.eq_ignore_ascii_case("[Gmail]/Important")
        || scope.eq_ignore_ascii_case("[Gmail]/Starred")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gmail_folder_priority_is_deterministic() {
        assert_eq!(gmail_folder_priority("INBOX"), 0);
        assert_eq!(gmail_folder_priority("-=sea@eps-group.pro"), 1);
        assert_eq!(
            gmail_folder_priority("[Gmail]/&BB4EQgQ,BEAEMAQyBDsENQQ9BD0ESwQ1-"),
            2
        );
        assert_eq!(
            gmail_folder_priority("[Gmail]/&BBIEQQRP- &BD8EPgRHBEIEMA-"),
            3
        );
        assert_eq!(gmail_folder_priority("[Gmail]/All Mail"), 3);
        assert!(is_gmail_duplicate_virtual_folder("[Gmail]/Important"));
        assert!(is_gmail_duplicate_virtual_folder("[Gmail]/Starred"));
    }
}
