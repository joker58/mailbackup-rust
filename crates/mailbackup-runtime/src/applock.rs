use hmac::{Hmac, Mac};
use rand::RngCore;
use sha2::Sha256;

use mailbackup_core::{CoreError, Result};

const ITERATIONS: u32 = 120_000;
const PREFIX: &str = "pbkdf2-sha256";

type HmacSha256 = Hmac<Sha256>;

/// Hash the local application password with PBKDF2-HMAC-SHA256. The resulting
/// string is stored in the secret store (OS keyring or encrypted vault), never
/// in SQLite settings or logs.
pub fn hash_password(password: &str) -> Result<String> {
    let password = password.trim();
    if password.chars().count() < 4 {
        return Err(CoreError::invalid(
            "Пароль должен содержать не менее 4 символов",
        ));
    }
    let mut salt = [0_u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut salt);
    let hash = pbkdf2(password.as_bytes(), &salt, ITERATIONS);
    Ok(format!(
        "{PREFIX}${ITERATIONS}${}${}",
        hex::encode(salt),
        hex::encode(hash)
    ))
}

pub fn verify_password(password: &str, encoded: &str) -> bool {
    let mut parts = encoded.split('$');
    if parts.next() != Some(PREFIX) {
        return false;
    }
    let iterations = parts.next().and_then(|value| value.parse::<u32>().ok());
    let salt = parts.next().and_then(|value| hex::decode(value).ok());
    let expected = parts.next().and_then(|value| hex::decode(value).ok());
    let (Some(iterations), Some(salt), Some(expected)) = (iterations, salt, expected) else {
        return false;
    };
    if iterations == 0 || expected.len() != 32 {
        return false;
    }
    let actual = pbkdf2(password.trim().as_bytes(), &salt, iterations);
    constant_time_eq(&actual, &expected)
}

fn pbkdf2(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut block = Vec::with_capacity(salt.len() + 4);
    block.extend_from_slice(salt);
    block.extend_from_slice(&1_u32.to_be_bytes());
    let mut mac = HmacSha256::new_from_slice(password).expect("HMAC accepts any key");
    mac.update(&block);
    let mut u: [u8; 32] = mac.finalize().into_bytes().into();
    let mut out = u;
    for _ in 1..iterations {
        let mut mac = HmacSha256::new_from_slice(password).expect("HMAC accepts any key");
        mac.update(&u);
        u = mac.finalize().into_bytes().into();
        for (left, right) in out.iter_mut().zip(u.iter()) {
            *left ^= right;
        }
    }
    out
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0_u8;
    for (left, right) in left.iter().zip(right.iter()) {
        difference |= left ^ right;
    }
    difference == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_and_verifies_password() {
        let hash = hash_password("correct horse").expect("hash");
        assert!(verify_password("correct horse", &hash));
        assert!(!verify_password("wrong", &hash));
    }

    #[test]
    fn rejects_short_password_and_bad_hash() {
        assert!(hash_password("abc").is_err());
        assert!(!verify_password("abc", "not-a-hash"));
    }
}
