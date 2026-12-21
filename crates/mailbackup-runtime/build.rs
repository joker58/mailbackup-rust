fn main() {
    // Rebuild all binaries that embed the OAuth client (GUI, CLI and the
    // Windows service) when a developer changes the compile-time override.
    for variable in [
        "MAILBACKUP_GOOGLE_CLIENT_ID",
        "MAILBACKUP_GOOGLE_CLIENT_SECRET",
    ] {
        println!("cargo:rerun-if-env-changed={variable}");
    }

    let has_id = std::env::var("MAILBACKUP_GOOGLE_CLIENT_ID")
        .ok()
        .is_some_and(|value| !value.trim().is_empty());
    let has_secret = std::env::var("MAILBACKUP_GOOGLE_CLIENT_SECRET")
        .ok()
        .is_some_and(|value| !value.trim().is_empty());
    if has_id && !has_secret {
        println!(
            "cargo:warning=MAILBACKUP_GOOGLE_CLIENT_SECRET is not set; Google Desktop clients require it for token refresh, so the built-in OAuth client will not be able to refresh tokens."
        );
    }
    if !has_id && has_secret {
        println!(
            "cargo:warning=MAILBACKUP_GOOGLE_CLIENT_ID is not set, so MAILBACKUP_GOOGLE_CLIENT_SECRET will not be used."
        );
    }
}
