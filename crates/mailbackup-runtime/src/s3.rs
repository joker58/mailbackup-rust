use std::path::Path;
use std::sync::Arc;

use object_store::aws::AmazonS3Builder;
use object_store::path::Path as ObjectPath;
use object_store::{ObjectStore, ObjectStoreExt};

use mailbackup_core::{CoreError, Result, S3Config};

#[derive(Clone)]
pub struct S3Mirror {
    store: Arc<dyn ObjectStore>,
    prefix: String,
}

impl S3Mirror {
    pub fn from_config(config: &S3Config, secret: &str) -> Result<Option<Self>> {
        if !config.enabled {
            return Ok(None);
        }
        if config.bucket.trim().is_empty() {
            return Err(CoreError::config("S3: не задан bucket"));
        }
        if config.access_key.trim().is_empty() || secret.is_empty() {
            return Err(CoreError::config("S3: не заданы access key/secret key"));
        }
        let region = if config.region.trim().is_empty() {
            "us-east-1"
        } else {
            config.region.trim()
        };
        let mut builder = AmazonS3Builder::new()
            .with_bucket_name(config.bucket.trim())
            .with_region(region)
            .with_access_key_id(config.access_key.trim())
            .with_secret_access_key(secret)
            .with_virtual_hosted_style_request(!config.path_style);
        if !config.endpoint.trim().is_empty() {
            builder = builder
                .with_endpoint(config.endpoint.trim())
                .with_allow_http(config.endpoint.trim().starts_with("http://"));
        }
        let store = builder
            .build()
            .map_err(|error| CoreError::config(format!("S3: {error}")))?;
        Ok(Some(Self {
            store: Arc::new(store),
            prefix: config.prefix.trim_matches('/').to_string(),
        }))
    }

    fn key(&self, relative: &str) -> ObjectPath {
        let relative = relative.trim_start_matches('/');
        if self.prefix.is_empty() {
            ObjectPath::from(relative)
        } else {
            ObjectPath::from(format!("{}/{}", self.prefix, relative))
        }
    }

    /// Uploads every regular archive file. The local archive remains the
    /// source of truth; S3 is a durable mirror that can be restored later.
    pub async fn upload_archive(&self, root: &Path) -> Result<(u64, u64)> {
        let mut files = Vec::new();
        collect_files(root, root, &mut files).await?;
        let mut uploaded = 0_u64;
        let mut bytes = 0_u64;
        for relative in files {
            let source = root.join(&relative);
            let data = tokio::fs::read(&source).await?;
            let size = data.len() as u64;
            self.store
                .put(&self.key(&relative), data.into())
                .await
                .map_err(|error| CoreError::storage(format!("S3 upload {relative}: {error}")))?;
            uploaded += 1;
            bytes += size;
        }
        Ok((uploaded, bytes))
    }

    /// Fetches a file into the local cache if it is missing there.
    pub async fn ensure_local(&self, root: &Path, relative: &str) -> Result<bool> {
        let destination = root.join(relative);
        if tokio::fs::try_exists(&destination).await.unwrap_or(false) {
            return Ok(false);
        }
        let data = self
            .store
            .get(&self.key(relative))
            .await
            .map_err(|error| CoreError::storage(format!("S3 download {relative}: {error}")))?
            .bytes()
            .await
            .map_err(|error| CoreError::storage(format!("S3 download {relative}: {error}")))?;
        if let Some(parent) = destination.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::write(&destination, data).await?;
        Ok(true)
    }
}

async fn collect_files(root: &Path, directory: &Path, out: &mut Vec<String>) -> Result<()> {
    let mut stack = vec![directory.to_path_buf()];
    while let Some(directory) = stack.pop() {
        let mut entries = tokio::fs::read_dir(&directory).await?;
        while let Some(entry) = entries.next_entry().await? {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(".mb-") {
                continue;
            }
            let file_type = entry.file_type().await?;
            if file_type.is_dir() {
                stack.push(path);
            } else if file_type.is_file() {
                let relative = path
                    .strip_prefix(root)
                    .map_err(|_| CoreError::storage("S3: путь вне архива"))?
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push(relative);
            }
        }
    }
    out.retain(|path| !path.starts_with("_meta/objects/"));
    out.sort();
    Ok(())
}

pub fn mirror_from_settings(
    settings: &mailbackup_core::Settings,
    secret: &str,
) -> Result<Option<S3Mirror>> {
    S3Mirror::from_config(&settings.s3, secret)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_s3_returns_no_mirror() {
        let config = S3Config::default();
        assert!(S3Mirror::from_config(&config, "")
            .expect("disabled")
            .is_none());
    }

    #[test]
    fn enabled_s3_requires_bucket_and_keys() {
        let config = S3Config {
            enabled: true,
            ..Default::default()
        };
        assert!(S3Mirror::from_config(&config, "secret").is_err());
    }
}
