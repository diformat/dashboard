use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use reqwest::{header, Client, Method, StatusCode};
use sha2::{Digest, Sha256};

use crate::{config::R2Config, error::AppError, models::build_media_url};

type HmacSha256 = Hmac<Sha256>;

#[derive(Clone)]
pub enum StorageClient {
    Local(LocalStorage),
    R2(R2Storage),
}

impl StorageClient {
    pub fn kind_name(&self) -> &'static str {
        match self {
            StorageClient::Local(_) => "local",
            StorageClient::R2(_) => "r2",
        }
    }

    pub fn public_url(&self, key: &str) -> String {
        match self {
            StorageClient::Local(s) => build_media_url(&s.public_base_url, key),
            StorageClient::R2(s) => build_media_url(&s.public_base_url, key),
        }
    }

    pub async fn put_object(
        &self,
        key: &str,
        bytes: Vec<u8>,
        content_type: &str,
    ) -> Result<(), AppError> {
        match self {
            StorageClient::Local(s) => s.put_object(key, &bytes).await,
            StorageClient::R2(s) => s.put_object(key, bytes, content_type).await,
        }
    }

    pub async fn get_object(&self, key: &str) -> Result<Vec<u8>, AppError> {
        match self {
            StorageClient::Local(s) => s.read_object(key).await,
            StorageClient::R2(s) => s.get_object(key).await,
        }
    }

    pub async fn delete_object(&self, key: &str) -> Result<(), AppError> {
        match self {
            StorageClient::Local(s) => s.delete_object(key).await,
            StorageClient::R2(s) => s.delete_object(key).await,
        }
    }
}

#[derive(Clone)]
pub struct LocalStorage {
    pub base_dir: PathBuf,
    pub public_base_url: String,
}

impl LocalStorage {
    pub async fn new(
        base_dir: impl Into<PathBuf>,
        public_base_url: String,
    ) -> Result<Self, AppError> {
        let base_dir = base_dir.into();
        tokio::fs::create_dir_all(&base_dir)
            .await
            .map_err(|e| AppError::Internal(format!("Failed to create local storage dir: {e}")))?;
        Ok(Self {
            base_dir,
            public_base_url,
        })
    }

    pub fn resolve_safe_path(&self, key: &str) -> Result<PathBuf, AppError> {
        if key.is_empty() || key.contains('\0') || key.starts_with('/') || key.starts_with('\\') {
            return Err(AppError::BadRequest("Invalid storage key".to_string()));
        }

        let rel = Path::new(key);
        let mut clean = PathBuf::new();
        for comp in rel.components() {
            match comp {
                Component::Normal(part) => clean.push(part),
                _ => return Err(AppError::BadRequest("Invalid storage key".to_string())),
            }
        }

        if clean.as_os_str().is_empty() {
            return Err(AppError::BadRequest("Invalid storage key".to_string()));
        }

        Ok(self.base_dir.join(clean))
    }

    pub async fn put_object(&self, key: &str, bytes: &[u8]) -> Result<(), AppError> {
        let full_path = self.resolve_safe_path(key)?;
        if let Some(parent) = full_path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| AppError::Internal(format!("Failed to create upload subdir: {e}")))?;
        }
        tokio::fs::write(&full_path, bytes)
            .await
            .map_err(|e| AppError::Internal(format!("Failed to write local object: {e}")))?;
        Ok(())
    }

    pub async fn read_object(&self, key: &str) -> Result<Vec<u8>, AppError> {
        let full_path = self.resolve_safe_path(key)?;
        match tokio::fs::read(&full_path).await {
            Ok(data) => Ok(data),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(AppError::NotFound("Media object not found".to_string()))
            }
            Err(e) => Err(AppError::Internal(format!(
                "Failed to read local object: {e}"
            ))),
        }
    }

    pub async fn delete_object(&self, key: &str) -> Result<(), AppError> {
        let full_path = self.resolve_safe_path(key)?;
        match tokio::fs::remove_file(&full_path).await {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(AppError::Internal(format!(
                "Failed to delete local object: {e}"
            ))),
        }
    }
}

#[derive(Clone)]
pub struct R2Storage {
    client: Client,
    config: R2Config,
    pub public_base_url: String,
    host: String,
    base_path: String,
}

impl R2Storage {
    pub fn new(config: R2Config, public_base_url: String) -> Result<Self, AppError> {
        let parsed = reqwest::Url::parse(&config.endpoint)
            .map_err(|e| AppError::Internal(format!("Invalid R2_ENDPOINT: {e}")))?;

        let host = match parsed.port() {
            Some(port) => format!(
                "{}:{port}",
                parsed
                    .host_str()
                    .ok_or_else(|| AppError::Internal("R2_ENDPOINT missing host".to_string()))?
            ),
            None => parsed
                .host_str()
                .ok_or_else(|| AppError::Internal("R2_ENDPOINT missing host".to_string()))?
                .to_string(),
        };

        let base_path = parsed.path().trim_end_matches('/').to_string();

        let client = Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .map_err(|e| AppError::Internal(format!("Failed to build HTTP client: {e}")))?;

        Ok(Self {
            client,
            config,
            public_base_url,
            host,
            base_path,
        })
    }

    fn canonical_uri(&self, key: &str) -> String {
        let key_trimmed = key.trim_start_matches('/');
        let raw_path = if self.base_path.is_empty() {
            format!("/{}/{key_trimmed}", self.config.bucket)
        } else {
            format!("{}/{}/{key_trimmed}", self.base_path, self.config.bucket)
        };
        aws_uri_encode_path(&raw_path)
    }

    fn object_url(&self, canonical_uri: &str) -> String {
        let origin = format!(
            "{}://{}",
            if self.config.endpoint.starts_with("http://") {
                "http"
            } else {
                "https"
            },
            self.host
        );
        format!("{origin}{canonical_uri}")
    }

    pub async fn put_object(
        &self,
        key: &str,
        bytes: Vec<u8>,
        content_type: &str,
    ) -> Result<(), AppError> {
        let now = Utc::now();
        let canonical_uri = self.canonical_uri(key);
        let url = self.object_url(&canonical_uri);
        let payload_hash = sha256_hex(&bytes);
        let cache_control = "public, max-age=31536000, immutable";

        let headers_to_sign = vec![
            ("cache-control", cache_control),
            ("content-type", content_type),
            ("host", self.host.as_str()),
            ("x-amz-content-sha256", payload_hash.as_str()),
        ];

        let (amz_date, authorization) = sign_sigv4(
            "PUT",
            &canonical_uri,
            "",
            &headers_to_sign,
            &payload_hash,
            &self.config.access_key_id,
            &self.config.secret_access_key,
            &self.config.region,
            "s3",
            now,
        );

        let resp = self
            .client
            .request(Method::PUT, &url)
            .header(header::HOST, &self.host)
            .header(header::CONTENT_TYPE, content_type)
            .header(header::CACHE_CONTROL, cache_control)
            .header("x-amz-content-sha256", &payload_hash)
            .header("x-amz-date", &amz_date)
            .header(header::AUTHORIZATION, &authorization)
            .body(bytes)
            .send()
            .await
            .map_err(|e| AppError::Internal(format!("R2 PUT request failed: {e}")))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(AppError::Internal(format!(
                "R2 PUT failed with HTTP {status}: {text}"
            )));
        }

        Ok(())
    }

    pub async fn get_object(&self, key: &str) -> Result<Vec<u8>, AppError> {
        let now = Utc::now();
        let canonical_uri = self.canonical_uri(key);
        let url = self.object_url(&canonical_uri);
        let payload_hash = sha256_hex(b"");

        let headers_to_sign = vec![
            ("host", self.host.as_str()),
            ("x-amz-content-sha256", payload_hash.as_str()),
        ];

        let (amz_date, authorization) = sign_sigv4(
            "GET",
            &canonical_uri,
            "",
            &headers_to_sign,
            &payload_hash,
            &self.config.access_key_id,
            &self.config.secret_access_key,
            &self.config.region,
            "s3",
            now,
        );

        let resp = self
            .client
            .request(Method::GET, &url)
            .header(header::HOST, &self.host)
            .header("x-amz-content-sha256", &payload_hash)
            .header("x-amz-date", &amz_date)
            .header(header::AUTHORIZATION, &authorization)
            .send()
            .await
            .map_err(|e| AppError::Internal(format!("R2 GET request failed: {e}")))?;

        if resp.status() == StatusCode::NOT_FOUND {
            return Err(AppError::NotFound("Storage object not found".to_string()));
        }

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(AppError::Internal(format!(
                "R2 GET failed with HTTP {status}: {text}"
            )));
        }

        resp.bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| AppError::Internal(format!("Failed reading R2 GET body: {e}")))
    }

    pub async fn delete_object(&self, key: &str) -> Result<(), AppError> {
        let now = Utc::now();
        let canonical_uri = self.canonical_uri(key);
        let url = self.object_url(&canonical_uri);
        let payload_hash = sha256_hex(b"");

        let headers_to_sign = vec![
            ("host", self.host.as_str()),
            ("x-amz-content-sha256", payload_hash.as_str()),
        ];

        let (amz_date, authorization) = sign_sigv4(
            "DELETE",
            &canonical_uri,
            "",
            &headers_to_sign,
            &payload_hash,
            &self.config.access_key_id,
            &self.config.secret_access_key,
            &self.config.region,
            "s3",
            now,
        );

        let resp = self
            .client
            .request(Method::DELETE, &url)
            .header(header::HOST, &self.host)
            .header("x-amz-content-sha256", &payload_hash)
            .header("x-amz-date", &amz_date)
            .header(header::AUTHORIZATION, &authorization)
            .send()
            .await
            .map_err(|e| AppError::Internal(format!("R2 DELETE request failed: {e}")))?;

        if resp.status().is_success() || resp.status() == StatusCode::NOT_FOUND {
            return Ok(());
        }

        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        Err(AppError::Internal(format!(
            "R2 DELETE failed with HTTP {status}: {text}"
        )))
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

/// Percent-encodes each path segment according to AWS SigV4 (RFC 3986 unreserved set) while keeping `/`.
pub fn aws_uri_encode_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        if matches!(
            byte,
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/'
        ) {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push_str(&format!("{byte:02X}"));
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn sign_sigv4(
    method: &str,
    canonical_uri: &str,
    canonical_query: &str,
    extra_headers: &[(&str, &str)],
    payload_hash: &str,
    access_key_id: &str,
    secret_access_key: &str,
    region: &str,
    service: &str,
    now: DateTime<Utc>,
) -> (String, String) {
    let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
    let date_stamp = now.format("%Y%m%d").to_string();

    let mut headers: Vec<(String, String)> = extra_headers
        .iter()
        .map(|(k, v)| (k.to_lowercase(), v.trim().to_string()))
        .collect();
    headers.push(("x-amz-date".to_string(), amz_date.clone()));
    headers.sort_by(|a, b| a.0.cmp(&b.0));

    let canonical_headers: String = headers.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();

    let signed_headers = headers
        .iter()
        .map(|(k, _)| k.as_str())
        .collect::<Vec<_>>()
        .join(";");

    let canonical_request = format!(
        "{method}\n{canonical_uri}\n{canonical_query}\n{canonical_headers}\n{signed_headers}\n{payload_hash}"
    );

    let credential_scope = format!("{date_stamp}/{region}/{service}/aws4_request");
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{credential_scope}\n{}",
        sha256_hex(canonical_request.as_bytes())
    );

    let k_date = hmac_sha256(
        format!("AWS4{secret_access_key}").as_bytes(),
        date_stamp.as_bytes(),
    );
    let k_region = hmac_sha256(&k_date, region.as_bytes());
    let k_service = hmac_sha256(&k_region, service.as_bytes());
    let k_signing = hmac_sha256(&k_service, b"aws4_request");
    let signature = hex::encode(hmac_sha256(&k_signing, string_to_sign.as_bytes()));

    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/{credential_scope}, SignedHeaders={signed_headers}, Signature={signature}"
    );

    (amz_date, authorization)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn test_aws_uri_encode_path() {
        assert_eq!(
            aws_uri_encode_path("/my-bucket/carousels/a b/slide_1.png"),
            "/my-bucket/carousels/a%20b/slide_1.png"
        );
        assert_eq!(
            aws_uri_encode_path("/bucket/file+1~ok.webp"),
            "/bucket/file%2B1~ok.webp"
        );
    }

    #[test]
    fn test_sigv4_deterministic_signature() {
        let now = Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap();
        let payload_hash = sha256_hex(b"hello-r2");
        let headers = [
            ("content-type", "image/png"),
            ("host", "acct.r2.cloudflarestorage.com"),
            ("x-amz-content-sha256", payload_hash.as_str()),
        ];

        let (amz_date, auth_a) = sign_sigv4(
            "PUT",
            "/diformat-media/carousels/123/456.png",
            "",
            &headers,
            &payload_hash,
            "AKIAEXAMPLE",
            "SECRETEXAMPLE",
            "auto",
            "s3",
            now,
        );
        let (_, auth_b) = sign_sigv4(
            "PUT",
            "/diformat-media/carousels/123/456.png",
            "",
            &headers,
            &payload_hash,
            "AKIAEXAMPLE",
            "SECRETEXAMPLE",
            "auto",
            "s3",
            now,
        );

        assert_eq!(amz_date, "20261224T120000Z");
        assert_eq!(auth_a, auth_b);
        assert!(auth_a.starts_with(
            "AWS4-HMAC-SHA256 Credential=AKIAEXAMPLE/20261224/auto/s3/aws4_request, SignedHeaders=content-type;host;x-amz-content-sha256;x-amz-date, Signature="
        ));
    }

    #[tokio::test]
    async fn test_local_storage_rejects_traversal() {
        let tmp = tempfile::tempdir().unwrap();
        let storage = LocalStorage::new(tmp.path(), "http://localhost:8080/media".to_string())
            .await
            .unwrap();
        assert!(storage.resolve_safe_path("../secret").is_err());
        assert!(storage.resolve_safe_path("/etc/passwd").is_err());
        assert!(storage.resolve_safe_path("a/../../b").is_err());
        assert!(storage.resolve_safe_path("carousels/1/2.png").is_ok());
    }
}
