use std::io::Read;
use std::path::Path;

use chacha20poly1305::aead::{Aead, KeyInit, OsRng};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use rand::RngCore;

use mailbackup_core::{CoreError, Result};

use crate::atomic;

pub type ArchiveKey = [u8; 32];
const MAGIC: &[u8; 8] = b"MBENC001";
const NONCE_LEN: usize = 24;

fn is_compressed(relative: &str) -> bool {
    relative.ends_with(".gz") || relative.ends_with(".gz.enc")
}

pub fn is_encrypted(relative: &str) -> bool {
    relative.ends_with(".enc")
}

/// Converts a logical archive path to the stored path for the chosen mode.
pub fn stored_path(relative: &str, compress: bool, encrypt: bool) -> String {
    let mut value = relative.to_string();
    if compress && !value.ends_with(".gz") {
        value.push_str(".gz");
    }
    if encrypt && !value.ends_with(".enc") {
        value.push_str(".enc");
    }
    value
}

pub fn encrypt_bytes(data: &[u8], key: &ArchiveKey) -> Result<Vec<u8>> {
    let cipher = XChaCha20Poly1305::new(key.into());
    let mut nonce = [0_u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce);
    let ciphertext = cipher
        .encrypt(XNonce::from_slice(&nonce), data)
        .map_err(|error| CoreError::storage(format!("Ошибка шифрования архива: {error}")))?;
    let mut output = Vec::with_capacity(MAGIC.len() + NONCE_LEN + ciphertext.len());
    output.extend_from_slice(MAGIC);
    output.extend_from_slice(&nonce);
    output.extend_from_slice(&ciphertext);
    Ok(output)
}

pub fn decrypt_bytes(data: &[u8], key: &ArchiveKey) -> Result<Vec<u8>> {
    if data.len() < MAGIC.len() + NONCE_LEN || &data[..MAGIC.len()] != MAGIC {
        return Err(CoreError::storage("Файл не является зашифрованным архивом"));
    }
    let cipher = XChaCha20Poly1305::new(key.into());
    let nonce = &data[MAGIC.len()..MAGIC.len() + NONCE_LEN];
    cipher
        .decrypt(XNonce::from_slice(nonce), &data[MAGIC.len() + NONCE_LEN..])
        .map_err(|_| {
            CoreError::storage("Не удалось расшифровать архив: неверный ключ или файл повреждён")
        })
}

/// Reads an archive file and transparently decrypts/decompresses it.
pub async fn read_archive_file(
    base: &Path,
    relative: &str,
    key: Option<&ArchiveKey>,
) -> Result<Vec<u8>> {
    let raw = atomic::read_relative(base, relative).await?;
    let mut data = if is_encrypted(relative) {
        let key = key
            .ok_or_else(|| CoreError::config("Архив зашифрован, но ключ шифрования недоступен"))?;
        decrypt_bytes(&raw, key)?
    } else {
        raw
    };
    if is_compressed(relative) {
        let relative = relative.to_string();
        data = tokio::task::spawn_blocking(move || {
            let mut decoder = GzDecoder::new(data.as_slice());
            let mut output = Vec::new();
            decoder.read_to_end(&mut output).map_err(|error| {
                CoreError::storage(format!("Ошибка распаковки {relative}: {error}"))
            })?;
            Ok::<Vec<u8>, CoreError>(output)
        })
        .await
        .map_err(|error| CoreError::storage(format!("Ошибка распаковки: {error}")))??;
    }
    Ok(data)
}

/// Gzip-compresses `source` into `destination` in a blocking thread.
pub async fn gzip_file(source: &Path, destination: &Path) -> Result<()> {
    let source = source.to_path_buf();
    let destination = destination.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let mut input = std::fs::File::open(&source)?;
        let output = std::fs::File::create(&destination)?;
        let mut encoder = GzEncoder::new(output, Compression::default());
        std::io::copy(&mut input, &mut encoder)?;
        let output = encoder.finish()?;
        output.sync_all()?;
        Ok::<(), std::io::Error>(())
    })
    .await
    .map_err(|error| CoreError::storage(format!("Ошибка сжатия: {error}")))?
    .map_err(|error| CoreError::storage(format!("Ошибка сжатия: {error}")))?;
    Ok(())
}

pub async fn encrypt_file(source: &Path, destination: &Path, key: ArchiveKey) -> Result<()> {
    let source = source.to_path_buf();
    let destination = destination.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let data = std::fs::read(&source)?;
        let encrypted = encrypt_bytes(&data, &key)?;
        let mut output = std::fs::File::create(&destination)?;
        std::io::Write::write_all(&mut output, &encrypted)?;
        output.sync_all()?;
        Ok::<(), CoreError>(())
    })
    .await
    .map_err(|error| CoreError::storage(format!("Ошибка шифрования: {error}")))??;
    Ok(())
}
