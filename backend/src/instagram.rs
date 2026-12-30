use std::{collections::HashSet, net::IpAddr, time::Duration as StdDuration};

use base64::{
    engine::general_purpose::{STANDARD as BASE64_STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use chrono::{DateTime, Duration, Utc};
use hmac::{Hmac, Mac};
use rand::{distributions::Alphanumeric, Rng};
use reqwest::Client;
use ring::{
    aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN},
    rand::{SecureRandom, SystemRandom},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use url::Url;

use crate::{
    config::{Config, MetaInstagramConfig},
    error::AppError,
    models::{
        InstagramConfigSummary, InstagramPreflightResponse, InstagramPreflightSlideIssue,
        InstagramQuotaDto, SlideDto,
    },
    AppState,
};

type HmacSha256 = Hmac<Sha256>;

pub const MAX_IG_CAPTION_CHARS: usize = 2200;
pub const MAX_IG_IMAGE_BYTES: i64 = 8 * 1024 * 1024; // 8 MiB
pub const MAX_IG_CAROUSEL_ITEMS: usize = 20;
const MAX_ACCOUNT_DISCOVERY_PAGES: usize = 100;
const TOKEN_CIPHER_PREFIX: &str = "v1:";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetaErrorKind {
    TokenInvalid,
    MissingPermission,
    RateLimit,
    MediaError,
    Other,
}

#[derive(Debug, Clone)]
pub struct MetaApiError {
    pub kind: MetaErrorKind,
    pub code: Option<i64>,
    pub subcode: Option<i64>,
    pub message: String,
    pub status_code: Option<u16>,
}

impl std::fmt::Display for MetaApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (self.code, self.subcode) {
            (Some(code), Some(sub)) => {
                write!(f, "Meta Graph API error ({code}/{sub}): {}", self.message)
            }
            (Some(code), None) => write!(f, "Meta Graph API error ({code}): {}", self.message),
            _ => write!(f, "Meta Graph API error: {}", self.message),
        }
    }
}

impl std::error::Error for MetaApiError {}

impl From<MetaApiError> for AppError {
    fn from(err: MetaApiError) -> Self {
        match err.kind {
            MetaErrorKind::RateLimit => AppError::TooManyRequests(err.to_string()),
            MetaErrorKind::TokenInvalid => AppError::Conflict(format!(
                "Token Instagram Unified Login sudah tidak valid atau dicabut ({err}). Silakan hubungkan ulang akun."
            )),
            MetaErrorKind::MissingPermission => AppError::Forbidden(format!(
                "Izin Meta belum lengkap ({err}). Periksa config_id dan hubungkan ulang akun."
            )),
            _ => AppError::BadGateway(err.to_string()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExchangedToken {
    pub access_token: String,
    pub token_type: String,
    pub expires_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone)]
pub struct DiscoveredAccount {
    pub ig_account_id: String,
    pub username: Option<String>,
    pub name: Option<String>,
    pub profile_picture_url: Option<String>,
    pub followers_count: Option<i64>,
    pub media_count: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct DiscoveredIdentity {
    pub system_user_id: Option<String>,
    pub client_business_id: Option<String>,
    pub granted_scopes: Vec<String>,
    pub permissions_source: &'static str,
    pub accounts: Vec<DiscoveredAccount>,
}

#[derive(Debug, Clone)]
pub struct PublishedInstagramMedia {
    pub ig_media_id: String,
    pub permalink: Option<String>,
    pub creation_id: String,
    pub is_carousel: bool,
}

#[derive(Debug, Clone)]
pub struct ActiveConnectionSnapshot {
    pub id: String,
    pub ig_account_id: String,
    pub username: Option<String>,
    pub status: String,
}

#[derive(sqlx::FromRow)]
pub struct InstagramSettingsRow {
    pub app_id: Option<String>,
    pub app_secret_enc: Option<String>,
    pub unified_login_config_id: Option<String>,
    pub oauth_redirect_uri: Option<String>,
    pub webhook_verify_token: Option<String>,
    pub frontend_base_url: Option<String>,
    #[allow(dead_code)]
    pub updated_by: Option<String>,
    #[allow(dead_code)]
    pub updated_at: String,
}

pub fn generate_webhook_verify_token() -> String {
    let suffix: String = rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(32)
        .map(char::from)
        .collect();
    format!("dfmt_wh_{suffix}")
}

/// Loads effective Meta Unified Login config by overlaying non-empty values stored in
/// SQLite `instagram_settings` on top of environment defaults.
pub async fn load_effective_meta_config(
    state: &AppState,
) -> Result<(MetaInstagramConfig, bool), AppError> {
    let mut cfg = state.config.meta_instagram.clone();
    let mut has_db_overrides = false;

    let row: Option<InstagramSettingsRow> = sqlx::query_as(
        "SELECT app_id, app_secret_enc, unified_login_config_id, oauth_redirect_uri, \
         webhook_verify_token, frontend_base_url, updated_by, updated_at \
         FROM instagram_settings WHERE id = 1",
    )
    .fetch_optional(&state.pool)
    .await?;

    if let Some(r) = row {
        if let Some(v) = r
            .app_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            cfg.app_id = Some(v);
            has_db_overrides = true;
        }
        if let Some(ref enc) = r.app_secret_enc.filter(|s| !s.trim().is_empty()) {
            match decrypt_token(&state.config, enc) {
                Ok(secret) if !secret.trim().is_empty() => {
                    cfg.app_secret = Some(secret);
                    has_db_overrides = true;
                }
                Ok(_) => {}
                Err(err) => {
                    tracing::warn!(error = %err, "Failed to decrypt stored Instagram app_secret; falling back to env");
                }
            }
        }
        if let Some(v) = r
            .unified_login_config_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            cfg.unified_login_config_id = Some(v);
            has_db_overrides = true;
        }
        if let Some(v) = r
            .oauth_redirect_uri
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            cfg.oauth_redirect_uri = Some(v);
            has_db_overrides = true;
        }
        if let Some(v) = r
            .webhook_verify_token
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            cfg.webhook_verify_token = Some(v);
            has_db_overrides = true;
        }
        if let Some(v) = r
            .frontend_base_url
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
        {
            cfg.frontend_base_url = Some(v);
            has_db_overrides = true;
        }
    }

    Ok((cfg, has_db_overrides))
}

/// Ensures a webhook verify token exists (either from `.env` or auto-generated in SQLite)
/// so admins can copy it directly from `/integrations/instagram` into Meta App Dashboard.
pub async fn ensure_webhook_verify_token(
    state: &AppState,
    actor: &str,
) -> Result<(MetaInstagramConfig, bool), AppError> {
    let (cfg, has_db_overrides) = load_effective_meta_config(state).await?;
    if cfg.webhook_verify_token.is_some() {
        return Ok((cfg, has_db_overrides));
    }

    let generated = generate_webhook_verify_token();
    let now = Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO instagram_settings (id, webhook_verify_token, updated_by, updated_at) \
         VALUES (1, ?, ?, ?) \
         ON CONFLICT(id) DO UPDATE SET \
         webhook_verify_token = COALESCE(NULLIF(TRIM(webhook_verify_token), ''), excluded.webhook_verify_token), \
         updated_by = excluded.updated_by, \
         updated_at = excluded.updated_at",
    )
    .bind(&generated)
    .bind(actor)
    .bind(&now)
    .execute(&state.pool)
    .await?;

    load_effective_meta_config(state).await
}

pub fn config_summary(
    cfg: &MetaInstagramConfig,
    include_admin_values: bool,
    has_db_overrides: bool,
) -> InstagramConfigSummary {
    let mut missing = Vec::new();
    if cfg.app_id.is_none() {
        missing.push("META_APP_ID".to_string());
    }
    if cfg.app_secret.is_none() {
        missing.push("META_APP_SECRET".to_string());
    }
    if cfg.unified_login_config_id.is_none() {
        missing.push("META_UNIFIED_LOGIN_CONFIG_ID".to_string());
    }
    if cfg.oauth_redirect_uri.is_none() {
        missing.push("META_OAUTH_REDIRECT_URI".to_string());
    }

    InstagramConfigSummary {
        configured: missing.is_empty(),
        missing_env_vars: missing,
        graph_version: cfg.graph_version.clone(),
        graph_host: Url::parse(&cfg.graph_base_url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| "graph.facebook.com".to_string()),
        login_type: "Facebook Login for Business (Unified Login)".to_string(),
        has_app_id: cfg.app_id.is_some(),
        has_app_secret: cfg.app_secret.is_some(),
        has_config_id: cfg.unified_login_config_id.is_some(),
        has_webhook_verify_token: cfg.webhook_verify_token.is_some(),
        app_id: if include_admin_values {
            cfg.app_id.clone()
        } else {
            None
        },
        unified_login_config_id: if include_admin_values {
            cfg.unified_login_config_id.clone()
        } else {
            None
        },
        webhook_verify_token: if include_admin_values {
            cfg.webhook_verify_token.clone()
        } else {
            None
        },
        has_db_overrides,
        oauth_redirect_uri: cfg.oauth_redirect_uri.clone(),
        configured_permissions: cfg.configured_permissions.clone(),
        allow_insecure_media_urls: cfg.allow_insecure_media_urls,
        frontend_base_url: cfg.frontend_base_url.clone(),
    }
}

fn derive_token_key(config: &Config) -> [u8; 32] {
    let mut hasher = Sha256::new();
    if let Some(ref key) = config.meta_instagram.token_encryption_key {
        hasher.update(b"diformat-meta-token-key-v1:");
        hasher.update(key.as_bytes());
    } else {
        hasher.update(b"diformat-meta-jwt-fallback-v1:");
        hasher.update(config.jwt_secret.as_bytes());
    }
    let digest = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

pub fn encrypt_token(config: &Config, plaintext: &str) -> Result<String, AppError> {
    let key_bytes = derive_token_key(config);
    let unbound = UnboundKey::new(&AES_256_GCM, &key_bytes)
        .map_err(|_| AppError::Internal("Failed to initialize AES-256-GCM key".to_string()))?;
    let key = LessSafeKey::new(unbound);

    let rng = SystemRandom::new();
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rng.fill(&mut nonce_bytes)
        .map_err(|_| AppError::Internal("Failed to generate random nonce".to_string()))?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let mut in_out = plaintext.as_bytes().to_vec();
    key.seal_in_place_append_tag(nonce, Aad::empty(), &mut in_out)
        .map_err(|_| AppError::Internal("Failed to encrypt access token".to_string()))?;

    let mut combined = Vec::with_capacity(NONCE_LEN + in_out.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&in_out);
    Ok(format!(
        "{TOKEN_CIPHER_PREFIX}{}",
        BASE64_STANDARD.encode(combined)
    ))
}

pub fn decrypt_token(config: &Config, encoded: &str) -> Result<String, AppError> {
    let b64 = encoded
        .strip_prefix(TOKEN_CIPHER_PREFIX)
        .ok_or_else(|| AppError::Internal("Unsupported encrypted token format".to_string()))?;
    let combined = BASE64_STANDARD
        .decode(b64)
        .map_err(|_| AppError::Internal("Corrupted encrypted token encoding".to_string()))?;
    if combined.len() <= NONCE_LEN {
        return Err(AppError::Internal(
            "Corrupted encrypted token length".to_string(),
        ));
    }

    let (nonce_slice, ciphertext) = combined.split_at(NONCE_LEN);
    let mut nonce_bytes = [0u8; NONCE_LEN];
    nonce_bytes.copy_from_slice(nonce_slice);
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let key_bytes = derive_token_key(config);
    let unbound = UnboundKey::new(&AES_256_GCM, &key_bytes)
        .map_err(|_| AppError::Internal("Failed to initialize AES-256-GCM key".to_string()))?;
    let key = LessSafeKey::new(unbound);

    let mut buf = ciphertext.to_vec();
    let plaintext = key
        .open_in_place(nonce, Aad::empty(), &mut buf)
        .map_err(|_| {
            AppError::Internal(
                "Failed to decrypt Meta access token (check META_TOKEN_ENCRYPTION_KEY)".to_string(),
            )
        })?;

    String::from_utf8(plaintext.to_vec())
        .map_err(|_| AppError::Internal("Decrypted access token is not valid UTF-8".to_string()))
}

fn build_http_client_with_timeout(timeout_secs: u64) -> Result<Client, MetaApiError> {
    Client::builder()
        .timeout(StdDuration::from_secs(timeout_secs))
        .build()
        .map_err(|e| MetaApiError {
            kind: MetaErrorKind::Other,
            code: None,
            subcode: None,
            message: format!("HTTP client init failed: {e}"),
            status_code: None,
        })
}

fn build_http_client() -> Result<Client, MetaApiError> {
    build_http_client_with_timeout(45)
}

fn graph_endpoint(cfg: &MetaInstagramConfig, path: &str) -> String {
    format!(
        "{}/{}/{}",
        cfg.graph_base_url.trim_end_matches('/'),
        cfg.graph_version.trim_matches('/'),
        path.trim_start_matches('/')
    )
}

fn classify_graph_error(status: Option<u16>, body: &Value, fallback_msg: &str) -> MetaApiError {
    let err_obj = body.get("error").unwrap_or(&Value::Null);
    let code = err_obj.get("code").and_then(Value::as_i64);
    let subcode = err_obj.get("error_subcode").and_then(Value::as_i64);
    let raw_msg = err_obj
        .get("message")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(fallback_msg);
    let message = sanitize_meta_error_message(raw_msg);

    let kind = if code == Some(190) {
        MetaErrorKind::TokenInvalid
    } else if matches!(code, Some(10 | 200)) {
        MetaErrorKind::MissingPermission
    } else if matches!(code, Some(4 | 9 | 17 | 32)) || subcode == Some(2207042) {
        MetaErrorKind::RateLimit
    } else if matches!(subcode, Some(2207004 | 2207026 | 2207052)) {
        MetaErrorKind::MediaError
    } else {
        MetaErrorKind::Other
    };

    MetaApiError {
        kind,
        code,
        subcode,
        message,
        status_code: status,
    }
}

fn sanitize_meta_error_message(msg: &str) -> String {
    let cleaned: String = msg.chars().take(360).collect();
    // Redact accidental query parameters carrying token or secret
    if cleaned.contains("access_token=") || cleaned.contains("client_secret=") {
        "Upstream Meta error (sensitive detail redacted)".to_string()
    } else {
        cleaned
    }
}

async fn graph_get(
    client: &Client,
    cfg: &MetaInstagramConfig,
    access_token: &str,
    path: &str,
    query: &[(&str, &str)],
) -> Result<Value, MetaApiError> {
    let mut url = Url::parse(&graph_endpoint(cfg, path)).map_err(|e| MetaApiError {
        kind: MetaErrorKind::Other,
        code: None,
        subcode: None,
        message: format!("Invalid Graph URL: {e}"),
        status_code: None,
    })?;
    if !query.is_empty() {
        let mut pairs = url.query_pairs_mut();
        for (k, v) in query {
            pairs.append_pair(k, v);
        }
    }

    let resp = client
        .get(url)
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|e| MetaApiError {
            kind: MetaErrorKind::Other,
            code: None,
            subcode: None,
            message: format!("Request to Meta Graph failed: {}", sanitize_reqwest_err(&e)),
            status_code: None,
        })?;

    let status = resp.status();
    let body: Value = resp
        .json()
        .await
        .unwrap_or_else(|_| json!({ "error": { "message": "Invalid JSON response from Meta" } }));

    if !status.is_success() || body.get("error").is_some() {
        return Err(classify_graph_error(
            Some(status.as_u16()),
            &body,
            &format!("HTTP {status}"),
        ));
    }

    Ok(body)
}

async fn graph_post_json(
    client: &Client,
    cfg: &MetaInstagramConfig,
    access_token: &str,
    path: &str,
    payload: &Value,
) -> Result<Value, MetaApiError> {
    let url = graph_endpoint(cfg, path);
    let resp = client
        .post(url)
        .bearer_auth(access_token)
        .json(payload)
        .send()
        .await
        .map_err(|e| MetaApiError {
            kind: MetaErrorKind::Other,
            code: None,
            subcode: None,
            message: format!("POST to Meta Graph failed: {}", sanitize_reqwest_err(&e)),
            status_code: None,
        })?;

    let status = resp.status();
    let body: Value = resp
        .json()
        .await
        .unwrap_or_else(|_| json!({ "error": { "message": "Invalid JSON response from Meta" } }));

    if !status.is_success() || body.get("error").is_some() {
        return Err(classify_graph_error(
            Some(status.as_u16()),
            &body,
            &format!("HTTP {status}"),
        ));
    }

    Ok(body)
}

async fn graph_post_form(
    client: &Client,
    cfg: &MetaInstagramConfig,
    access_token: &str,
    path: &str,
    form: &[(&str, &str)],
) -> Result<Value, MetaApiError> {
    let url = graph_endpoint(cfg, path);
    let resp = client
        .post(url)
        .bearer_auth(access_token)
        .form(form)
        .send()
        .await
        .map_err(|e| MetaApiError {
            kind: MetaErrorKind::Other,
            code: None,
            subcode: None,
            message: format!(
                "Form POST to Meta Graph failed: {}",
                sanitize_reqwest_err(&e)
            ),
            status_code: None,
        })?;

    let status = resp.status();
    let body: Value = resp
        .json()
        .await
        .unwrap_or_else(|_| json!({ "error": { "message": "Invalid JSON response from Meta" } }));

    if !status.is_success() || body.get("error").is_some() {
        return Err(classify_graph_error(
            Some(status.as_u16()),
            &body,
            &format!("HTTP {status}"),
        ));
    }

    Ok(body)
}

fn sanitize_reqwest_err(err: &reqwest::Error) -> String {
    if err.is_timeout() {
        "upstream timeout".to_string()
    } else if err.is_connect() {
        "connection failed".to_string()
    } else {
        "network error".to_string()
    }
}

/// Builds the official Meta Instagram API with Unified Login OAuth dialog URL.
/// Deliberately omits the `scope` parameter because Unified Login binds permissions & assets to `config_id`.
pub fn build_unified_login_url(
    cfg: &MetaInstagramConfig,
    state: &str,
    prompt_login: bool,
    rerequest: bool,
) -> Result<String, AppError> {
    let app_id = cfg
        .app_id
        .as_deref()
        .ok_or_else(|| AppError::BadRequest("META_APP_ID belum dikonfigurasi".to_string()))?;
    let config_id = cfg.unified_login_config_id.as_deref().ok_or_else(|| {
        AppError::BadRequest("META_UNIFIED_LOGIN_CONFIG_ID belum dikonfigurasi".to_string())
    })?;
    let redirect_uri = cfg.oauth_redirect_uri.as_deref().ok_or_else(|| {
        AppError::BadRequest("META_OAUTH_REDIRECT_URI belum dikonfigurasi".to_string())
    })?;

    let mut url = Url::parse(&cfg.oauth_dialog_base_url)
        .map_err(|e| AppError::Internal(format!("Invalid META_OAUTH_DIALOG_BASE_URL: {e}")))?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("client_id", app_id);
        pairs.append_pair("config_id", config_id);
        pairs.append_pair("redirect_uri", redirect_uri);
        pairs.append_pair("response_type", "code");
        pairs.append_pair("state", state);
        if prompt_login {
            pairs.append_pair("prompt", "login");
        }
        if rerequest {
            pairs.append_pair("auth_type", "rerequest");
        }
    }
    Ok(url.to_string())
}

/// Exchanges the OAuth authorization code once for a Business Integration System User Access Token (SUAT).
/// Does NOT perform legacy `ig_exchange_token` or `fb_exchange_token` hops.
pub async fn exchange_code_for_token(
    cfg: &MetaInstagramConfig,
    code: &str,
) -> Result<ExchangedToken, AppError> {
    let app_id = cfg
        .app_id
        .as_deref()
        .ok_or_else(|| AppError::BadRequest("META_APP_ID belum dikonfigurasi".to_string()))?;
    let app_secret = cfg
        .app_secret
        .as_deref()
        .ok_or_else(|| AppError::BadRequest("META_APP_SECRET belum dikonfigurasi".to_string()))?;
    let redirect_uri = cfg.oauth_redirect_uri.as_deref().ok_or_else(|| {
        AppError::BadRequest("META_OAUTH_REDIRECT_URI belum dikonfigurasi".to_string())
    })?;

    let client = build_http_client().map_err(AppError::from)?;
    let mut url = Url::parse(&graph_endpoint(cfg, "oauth/access_token"))
        .map_err(|e| AppError::Internal(format!("Invalid Graph token URL: {e}")))?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("client_id", app_id);
        pairs.append_pair("client_secret", app_secret);
        pairs.append_pair("redirect_uri", redirect_uri);
        pairs.append_pair("code", code);
    }

    let resp = client.get(url).send().await.map_err(|e| {
        AppError::BadGateway(format!(
            "Gagal menukar OAuth code ke Meta: {}",
            sanitize_reqwest_err(&e)
        ))
    })?;

    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or_else(
        |_| json!({ "error": { "message": "Invalid JSON from Meta token exchange" } }),
    );

    if !status.is_success() || body.get("error").is_some() {
        let meta_err = classify_graph_error(Some(status.as_u16()), &body, "Code exchange failed");
        return Err(meta_err.into());
    }

    let access_token = body
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            AppError::BadGateway("Meta tidak mengembalikan access_token yang valid".to_string())
        })?
        .to_string();

    let token_type = body
        .get("token_type")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("system_user")
        .to_string();

    let expires_at = body
        .get("expires_in")
        .and_then(Value::as_i64)
        .filter(|secs| *secs > 0)
        .map(|secs| Utc::now() + Duration::seconds(secs));

    Ok(ExchangedToken {
        access_token,
        token_type,
        expires_at,
    })
}

pub async fn discover_accounts_for_token(
    cfg: &MetaInstagramConfig,
    access_token: &str,
) -> Result<DiscoveredIdentity, MetaApiError> {
    let client = build_http_client()?;

    // Step 4: Under Unified Login, /me is the Business Integration System User.
    let me = graph_get(
        &client,
        cfg,
        access_token,
        "me",
        &[("fields", "id,client_business_id")],
    )
    .await?;
    let system_user_id = me.get("id").and_then(Value::as_str).map(str::to_string);
    let client_business_id = me
        .get("client_business_id")
        .and_then(Value::as_str)
        .map(str::to_string);

    // Best-effort observed permissions check; fall back to configured list without claiming consent.
    let (granted_scopes, permissions_source) = match graph_get(
        &client,
        cfg,
        access_token,
        "me/permissions",
        &[],
    )
    .await
    {
        Ok(perms) => {
            let observed: Vec<String> = perms
                .get("data")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter(|entry| {
                            entry.get("status").and_then(Value::as_str) == Some("granted")
                        })
                        .filter_map(|entry| {
                            entry
                                .get("permission")
                                .and_then(Value::as_str)
                                .map(str::to_string)
                        })
                        .collect()
                })
                .unwrap_or_default();
            if observed.is_empty() {
                (cfg.configured_permissions.clone(), "configuration")
            } else {
                (observed, "observed")
            }
        }
        Err(err) => {
            tracing::warn!(
                code = ?err.code,
                subcode = ?err.subcode,
                "Best-effort /me/permissions probe failed; falling back to configured permissions"
            );
            (cfg.configured_permissions.clone(), "configuration")
        }
    };

    // Step 5: Paginated discovery of every shared Instagram professional account.
    let mut basic_accounts: Vec<(String, Option<String>)> = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut seen_cursors = HashSet::new();
    let mut after: Option<String> = None;
    let mut complete = false;

    for _ in 0..MAX_ACCOUNT_DISCOVERY_PAGES {
        let mut params = vec![("fields", "id,username")];
        if let Some(ref cursor) = after {
            params.push(("after", cursor.as_str()));
        }
        let page = graph_get(
            &client,
            cfg,
            access_token,
            "me/assigned_instagram_accounts",
            &params,
        )
        .await?;

        let data = page
            .get("data")
            .and_then(Value::as_array)
            .ok_or_else(|| MetaApiError {
                kind: MetaErrorKind::Other,
                code: None,
                subcode: None,
                message: "Invalid assigned_instagram_accounts response".to_string(),
                status_code: None,
            })?;

        for item in data {
            if let Some(id) = item.get("id").and_then(Value::as_str) {
                if seen_ids.insert(id.to_string()) {
                    let username = item
                        .get("username")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    basic_accounts.push((id.to_string(), username));
                }
            }
        }

        let next_cursor = page
            .get("paging")
            .and_then(|p| p.get("cursors"))
            .and_then(|c| c.get("after"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());

        match next_cursor {
            None => {
                complete = true;
                break;
            }
            Some(cursor) if data.is_empty() || after.as_deref() == Some(cursor) => {
                complete = true;
                break;
            }
            Some(cursor) => {
                if !seen_cursors.insert(cursor.to_string()) {
                    return Err(MetaApiError {
                        kind: MetaErrorKind::Other,
                        code: None,
                        subcode: None,
                        message: "Repeated pagination cursor from assigned_instagram_accounts"
                            .to_string(),
                        status_code: None,
                    });
                }
                after = Some(cursor.to_string());
            }
        }
    }

    if !complete {
        return Err(MetaApiError {
            kind: MetaErrorKind::Other,
            code: None,
            subcode: None,
            message: "Account discovery exceeded pagination safety limit".to_string(),
            status_code: None,
        });
    }

    // Step 6: Enrich each discovered IG account on graph.facebook.com (omit legacy Instagram Login-only fields).
    let mut accounts = Vec::with_capacity(basic_accounts.len());
    for (ig_id, fallback_username) in basic_accounts {
        match fetch_account_profile(&client, cfg, access_token, &ig_id).await {
            Ok(mut profile) => {
                if profile.username.is_none() {
                    profile.username = fallback_username;
                }
                accounts.push(profile);
            }
            Err(err) => {
                if err.kind == MetaErrorKind::TokenInvalid {
                    return Err(err);
                }
                tracing::warn!(
                    ig_account_id = %ig_id,
                    code = ?err.code,
                    "Profile enrichment failed; using minimal account metadata"
                );
                accounts.push(DiscoveredAccount {
                    ig_account_id: ig_id,
                    username: fallback_username,
                    name: None,
                    profile_picture_url: None,
                    followers_count: None,
                    media_count: None,
                });
            }
        }
    }

    Ok(DiscoveredIdentity {
        system_user_id,
        client_business_id,
        granted_scopes,
        permissions_source,
        accounts,
    })
}

pub async fn fetch_single_account_profile(
    cfg: &MetaInstagramConfig,
    ig_account_id: &str,
    access_token: &str,
) -> Result<DiscoveredAccount, MetaApiError> {
    let client = build_http_client()?;
    fetch_account_profile(&client, cfg, access_token, ig_account_id).await
}

async fn fetch_account_profile(
    client: &Client,
    cfg: &MetaInstagramConfig,
    access_token: &str,
    ig_account_id: &str,
) -> Result<DiscoveredAccount, MetaApiError> {
    let body = graph_get(
        client,
        cfg,
        access_token,
        ig_account_id,
        &[(
            "fields",
            "id,username,name,profile_picture_url,followers_count,media_count",
        )],
    )
    .await?;

    Ok(DiscoveredAccount {
        ig_account_id: body
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or(ig_account_id)
            .to_string(),
        username: body
            .get("username")
            .and_then(Value::as_str)
            .map(str::to_string),
        name: body.get("name").and_then(Value::as_str).map(str::to_string),
        profile_picture_url: body
            .get("profile_picture_url")
            .and_then(Value::as_str)
            .map(str::to_string),
        followers_count: body.get("followers_count").and_then(Value::as_i64),
        media_count: body.get("media_count").and_then(Value::as_i64),
    })
}

pub async fn fetch_publishing_limit(
    cfg: &MetaInstagramConfig,
    ig_account_id: &str,
    access_token: &str,
) -> Result<InstagramQuotaDto, MetaApiError> {
    let client = build_http_client()?;
    let path = format!("{ig_account_id}/content_publishing_limit");
    let body = graph_get(
        &client,
        cfg,
        access_token,
        &path,
        &[("fields", "config,quota_usage")],
    )
    .await?;

    let entry = body
        .get("data")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .unwrap_or(&body);

    let quota_usage = entry
        .get("quota_usage")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let quota_total = entry
        .get("config")
        .and_then(|c| c.get("quota_total"))
        .and_then(Value::as_i64);
    let quota_duration_seconds = entry
        .get("config")
        .and_then(|c| c.get("quota_duration"))
        .and_then(Value::as_i64);
    let remaining = quota_total.map(|total| (total - quota_usage).max(0));

    Ok(InstagramQuotaDto {
        quota_usage,
        quota_total,
        quota_duration_seconds,
        remaining,
        checked_at: Utc::now().to_rfc3339(),
    })
}

pub async fn subscribe_account_webhooks(
    cfg: &MetaInstagramConfig,
    ig_account_id: &str,
    access_token: &str,
    fields: &[String],
) -> Result<Vec<String>, MetaApiError> {
    let client = build_http_client()?;
    let path = format!("{ig_account_id}/subscribed_apps");
    let joined = fields.join(",");
    let res = graph_post_form(
        &client,
        cfg,
        access_token,
        &path,
        &[("subscribed_fields", joined.as_str())],
    )
    .await?;

    if res.get("success").and_then(Value::as_bool) == Some(false) {
        return Err(MetaApiError {
            kind: MetaErrorKind::Other,
            code: None,
            subcode: None,
            message: "subscribed_apps returned success=false".to_string(),
            status_code: None,
        });
    }

    match verify_account_webhooks(cfg, ig_account_id, access_token).await {
        Ok(verified) if !verified.is_empty() => Ok(verified),
        _ => Ok(fields.to_vec()),
    }
}

pub async fn verify_account_webhooks(
    cfg: &MetaInstagramConfig,
    ig_account_id: &str,
    access_token: &str,
) -> Result<Vec<String>, MetaApiError> {
    let client = build_http_client()?;
    let path = format!("{ig_account_id}/subscribed_apps");
    let body = graph_get(&client, cfg, access_token, &path, &[]).await?;

    let mut out = Vec::new();
    if let Some(apps) = body.get("data").and_then(Value::as_array) {
        for app in apps {
            if let Some(fields) = app.get("subscribed_fields").and_then(Value::as_array) {
                for f in fields {
                    if let Some(name) = f.as_str() {
                        if !out.iter().any(|existing| existing == name) {
                            out.push(name.to_string());
                        }
                    }
                }
            }
        }
    }
    Ok(out)
}

pub fn compose_instagram_caption(caption: &str, hashtags: &[String]) -> String {
    let base = caption.trim();
    let base_lower = base.to_lowercase();
    let mut extras = Vec::new();
    for tag in hashtags {
        let trimmed = tag.trim();
        if trimmed.is_empty() {
            continue;
        }
        let normalized = if trimmed.starts_with('#') {
            trimmed.to_string()
        } else {
            format!("#{trimmed}")
        };
        if !base_lower.contains(&normalized.to_lowercase())
            && !extras
                .iter()
                .any(|e: &String| e.eq_ignore_ascii_case(&normalized))
        {
            extras.push(normalized);
        }
    }

    if extras.is_empty() {
        base.to_string()
    } else if base.is_empty() {
        extras.join(" ")
    } else {
        format!("{base}\n\n{}", extras.join(" "))
    }
}

fn is_public_ipv4(v4: std::net::Ipv4Addr) -> bool {
    let octets = v4.octets();
    let is_cgnat = octets[0] == 100 && (octets[1] & 0b1100_0000) == 64;
    !(v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || v4.is_multicast()
        || is_cgnat)
}

pub fn parse_meta_timestamp(ts: &str) -> Option<DateTime<Utc>> {
    let trimmed = ts.trim();
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.with_timezone(&Utc));
    }
    if let Ok(dt) = DateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S%z") {
        return Some(dt.with_timezone(&Utc));
    }
    None
}

pub fn is_public_https_media_url(raw_url: &str) -> bool {
    let Ok(url) = Url::parse(raw_url) else {
        return false;
    };
    if url.scheme() != "https" {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let lower = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
        || lower.ends_with(".internal")
    {
        return false;
    }

    if let Ok(ip) = lower
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
    {
        return match ip {
            IpAddr::V4(v4) => is_public_ipv4(v4),
            IpAddr::V6(v6) => {
                if let Some(mapped) = v6.to_ipv4_mapped() {
                    return is_public_ipv4(mapped);
                }
                if v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() {
                    return false;
                }
                let seg0 = v6.segments()[0];
                // Reject unique-local (fc00::/7) and link-local (fe80::/10)
                !((seg0 & 0xfe00) == 0xfc00 || (seg0 & 0xffc0) == 0xfe80)
            }
        };
    }

    // Must look like a public domain name containing a dot
    lower.contains('.')
}

pub fn evaluate_preflight(
    cfg: &MetaInstagramConfig,
    active_conn: Option<&ActiveConnectionSnapshot>,
    slides: &[SlideDto],
    caption: &str,
    hashtags: &[String],
) -> InstagramPreflightResponse {
    let mut blocking_issues = Vec::new();
    let mut warnings = Vec::new();
    let mut slide_issues = Vec::new();
    let mut non_jpeg_slide_ids = Vec::new();

    match active_conn {
        None => blocking_issues.push(
            "Belum ada akun Instagram Unified Login aktif. Hubungkan akun di menu Integrasi → Instagram."
                .to_string(),
        ),
        Some(conn) if conn.status != "active" => blocking_issues.push(format!(
            "Koneksi akun Instagram @{} berstatus '{}' — silakan hubungkan ulang terlebih dahulu.",
            conn.username.as_deref().unwrap_or(&conn.ig_account_id),
            conn.status
        )),
        Some(_) => {}
    }

    let combined_caption = compose_instagram_caption(caption, hashtags);
    let caption_length = combined_caption.chars().count();
    if caption_length > MAX_IG_CAPTION_CHARS {
        blocking_issues.push(format!(
            "Panjang caption + hashtags ({caption_length} karakter) melewati batas Instagram API ({MAX_IG_CAPTION_CHARS} karakter)."
        ));
    }

    let slide_count = slides.len();
    if slide_count == 0 {
        blocking_issues.push(
            "Minimal 1 slide gambar diperlukan (2–20 slide untuk postingan Carousel).".to_string(),
        );
    } else if slide_count > MAX_IG_CAROUSEL_ITEMS {
        blocking_issues.push(format!(
            "Jumlah slide ({slide_count}) melebihi batas maksimum Carousel Instagram ({MAX_IG_CAROUSEL_ITEMS} slide)."
        ));
    } else if slide_count == 1 {
        warnings.push(
            "Carousel berisi 1 slide akan dipublikasikan sebagai Single Image post.".to_string(),
        );
    }

    for slide in slides {
        let mut issues = Vec::new();
        if slide.mime_type != "image/jpeg" {
            non_jpeg_slide_ids.push(slide.id.clone());
            issues.push(format!(
                "Format '{}' tidak didukung Instagram Content Publishing API (wajib JPEG).",
                slide.mime_type
            ));
        }
        if slide.size_bytes > MAX_IG_IMAGE_BYTES {
            issues.push(format!(
                "Ukuran file melebihi 8 MB ({} bytes).",
                slide.size_bytes
            ));
        }
        if !cfg.allow_insecure_media_urls && !is_public_https_media_url(&slide.url) {
            issues.push(
                "URL media harus HTTPS publik agar server Meta dapat mengambil gambar (pastikan Cloudflare R2 / domain publik aktif)."
                    .to_string(),
            );
        }

        if slide.height > 0 {
            let ratio = slide.width as f64 / slide.height as f64;
            if !(0.79..=1.92).contains(&ratio) {
                warnings.push(format!(
                    "Slide #{} ({}) memiliki rasio {:.2}:1 di luar rentang ideal feed Instagram (4:5 hingga 1.91:1).",
                    slide.position + 1,
                    slide.filename,
                    ratio
                ));
            }
        }

        if !issues.is_empty() {
            for msg in &issues {
                blocking_issues.push(format!(
                    "Slide #{} ({}): {msg}",
                    slide.position + 1,
                    slide.filename
                ));
            }
            slide_issues.push(InstagramPreflightSlideIssue {
                slide_id: slide.id.clone(),
                position: slide.position,
                filename: slide.filename.clone(),
                mime_type: slide.mime_type.clone(),
                url: slide.url.clone(),
                issues,
            });
        }
    }

    InstagramPreflightResponse {
        ready_to_publish: blocking_issues.is_empty(),
        has_active_connection: active_conn.is_some(),
        active_account_id: active_conn.map(|c| c.ig_account_id.clone()),
        active_username: active_conn.and_then(|c| c.username.clone()),
        connection_status: active_conn.map(|c| c.status.clone()),
        caption_length,
        max_caption_length: MAX_IG_CAPTION_CHARS,
        slide_count,
        max_slides: MAX_IG_CAROUSEL_ITEMS,
        is_single_image: slide_count == 1,
        non_jpeg_slide_ids,
        blocking_issues,
        warnings,
        slide_issues,
    }
}

async fn wait_for_container_ready(
    client: &Client,
    cfg: &MetaInstagramConfig,
    access_token: &str,
    container_id: &str,
) -> Result<(), MetaApiError> {
    let attempts = cfg.container_poll_max_attempts.max(1);
    let interval = StdDuration::from_millis(cfg.container_poll_interval_ms);

    for attempt in 0..attempts {
        let status_body = graph_get(
            client,
            cfg,
            access_token,
            container_id,
            &[("fields", "status_code,status")],
        )
        .await?;

        let status_code = status_body
            .get("status_code")
            .and_then(Value::as_str)
            .unwrap_or("FINISHED")
            .to_ascii_uppercase();

        match status_code.as_str() {
            "FINISHED" | "PUBLISHED" => return Ok(()),
            "ERROR" | "EXPIRED" => {
                let detail = status_body
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("Container processing failed");
                return Err(MetaApiError {
                    kind: MetaErrorKind::MediaError,
                    code: None,
                    subcode: None,
                    message: format!(
                        "Media container {container_id} berstatus {status_code}: {detail}"
                    ),
                    status_code: None,
                });
            }
            _ => {
                if attempt + 1 < attempts && !interval.is_zero() {
                    tokio::time::sleep(interval).await;
                }
            }
        }
    }

    Err(MetaApiError {
        kind: MetaErrorKind::MediaError,
        code: None,
        subcode: None,
        message: format!("Timeout menunggu container {container_id} siap (status_code=FINISHED)"),
        status_code: None,
    })
}

fn is_transient_publish_error(err: &MetaApiError) -> bool {
    if err.kind != MetaErrorKind::Other {
        return false;
    }
    if matches!(err.code, Some(1 | 2)) {
        return true;
    }
    // Skip recovery for definitive 4xx client errors (400/401/403/404, etc.)
    if let Some(status) = err.status_code {
        if (400..500).contains(&status) {
            return false;
        }
    }
    true
}

async fn verify_publish_after_transient_error(
    client: &Client,
    cfg: &MetaInstagramConfig,
    access_token: &str,
    ig_account_id: &str,
    creation_id: &str,
    combined_caption: &str,
    is_carousel: bool,
) -> Option<PublishedInstagramMedia> {
    let settle_ms = if cfg.container_poll_interval_ms == 0 {
        0
    } else {
        cfg.container_poll_interval_ms.min(2000)
    };
    let mut is_published = false;

    for _ in 0..3 {
        if settle_ms > 0 {
            tokio::time::sleep(StdDuration::from_millis(settle_ms)).await;
        }
        let Ok(status_body) = graph_get(
            client,
            cfg,
            access_token,
            creation_id,
            &[("fields", "status_code,status")],
        )
        .await
        else {
            continue;
        };

        let status_code = status_body
            .get("status_code")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_uppercase();

        match status_code.as_str() {
            "PUBLISHED" => {
                is_published = true;
                break;
            }
            "ERROR" | "EXPIRED" => return None,
            _ => {}
        }
    }

    if !is_published {
        return None;
    }

    let media_path = format!("{ig_account_id}/media");
    let expected_caption_prefix: String = combined_caption.trim().chars().take(40).collect();
    let now = Utc::now();

    let mut recovered_id: Option<String> = None;
    let mut recovered_permalink: Option<String> = None;

    if let Ok(listing) = graph_get(
        client,
        cfg,
        access_token,
        &media_path,
        &[
            ("fields", "id,caption,permalink,timestamp,media_type"),
            ("limit", "5"),
        ],
    )
    .await
    {
        if let Some(items) = listing.get("data").and_then(Value::as_array) {
            let mut best_score: i32 = -1;
            for item in items {
                let Some(id) = item
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let media_type = item
                    .get("media_type")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_uppercase();
                let caption = item
                    .get("caption")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                let is_recent = item
                    .get("timestamp")
                    .and_then(Value::as_str)
                    .and_then(parse_meta_timestamp)
                    .map(|dt| (now - dt).num_seconds().abs() <= 300)
                    .unwrap_or(false);

                let type_matches = if is_carousel {
                    media_type == "CAROUSEL_ALBUM"
                } else {
                    media_type == "IMAGE" || media_type == "CAROUSEL_ALBUM"
                };
                let caption_matches = !expected_caption_prefix.is_empty()
                    && caption.starts_with(&expected_caption_prefix);

                // Never attribute an old unrelated IG post to the current publish attempt.
                if !(is_recent
                    && (caption_matches || (expected_caption_prefix.is_empty() && type_matches)))
                {
                    continue;
                }

                let score = (if caption_matches { 4 } else { 0 })
                    + (if type_matches { 2 } else { 0 })
                    + (if is_recent { 1 } else { 0 });

                if score > best_score {
                    best_score = score;
                    recovered_id = Some(id.to_string());
                    recovered_permalink = item
                        .get("permalink")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                }
            }
        }
    }

    Some(PublishedInstagramMedia {
        ig_media_id: recovered_id.unwrap_or_else(|| creation_id.to_string()),
        permalink: recovered_permalink,
        creation_id: creation_id.to_string(),
        is_carousel,
    })
}

pub async fn publish_to_instagram(
    cfg: &MetaInstagramConfig,
    ig_account_id: &str,
    access_token: &str,
    slides: &[SlideDto],
    combined_caption: &str,
) -> Result<PublishedInstagramMedia, MetaApiError> {
    if slides.is_empty() || slides.len() > MAX_IG_CAROUSEL_ITEMS {
        return Err(MetaApiError {
            kind: MetaErrorKind::MediaError,
            code: None,
            subcode: None,
            message: format!(
                "Jumlah slide harus antara 1 dan {MAX_IG_CAROUSEL_ITEMS} (ditemukan {})",
                slides.len()
            ),
            status_code: None,
        });
    }

    let client = build_http_client()?;
    let publish_client = build_http_client_with_timeout(90)?;
    let media_path = format!("{ig_account_id}/media");
    let publish_path = format!("{ig_account_id}/media_publish");

    let (creation_id, is_carousel) = if slides.len() == 1 {
        let slide = &slides[0];
        let mut body = json!({
            "image_url": slide.url,
            "caption": combined_caption,
        });
        let alt = slide.alt_text.trim();
        if !alt.is_empty() {
            body["alt_text"] = Value::String(alt.chars().take(1000).collect());
        }
        let created = graph_post_json(&client, cfg, access_token, &media_path, &body).await?;
        let cid = created
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| MetaApiError {
                kind: MetaErrorKind::Other,
                code: None,
                subcode: None,
                message: "Missing container id for single image upload".to_string(),
                status_code: None,
            })?
            .to_string();
        wait_for_container_ready(&client, cfg, access_token, &cid).await?;
        (cid, false)
    } else {
        let mut child_ids = Vec::with_capacity(slides.len());
        for slide in slides {
            let mut item_body = json!({
                "image_url": slide.url,
                "is_carousel_item": true,
            });
            let alt = slide.alt_text.trim();
            if !alt.is_empty() {
                item_body["alt_text"] = Value::String(alt.chars().take(1000).collect());
            }
            let created =
                graph_post_json(&client, cfg, access_token, &media_path, &item_body).await?;
            let child_id = created
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| MetaApiError {
                    kind: MetaErrorKind::Other,
                    code: None,
                    subcode: None,
                    message: format!(
                        "Missing child container id for slide #{}",
                        slide.position + 1
                    ),
                    status_code: None,
                })?
                .to_string();
            wait_for_container_ready(&client, cfg, access_token, &child_id).await?;
            child_ids.push(child_id);
        }

        let parent_body = json!({
            "media_type": "CAROUSEL",
            "children": child_ids.join(","),
            "caption": combined_caption,
        });
        let parent_created =
            graph_post_json(&client, cfg, access_token, &media_path, &parent_body).await?;
        let parent_id = parent_created
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| MetaApiError {
                kind: MetaErrorKind::Other,
                code: None,
                subcode: None,
                message: "Missing parent container id for carousel".to_string(),
                status_code: None,
            })?
            .to_string();
        wait_for_container_ready(&client, cfg, access_token, &parent_id).await?;
        (parent_id, true)
    };

    let publish_res = match graph_post_json(
        &publish_client,
        cfg,
        access_token,
        &publish_path,
        &json!({ "creation_id": creation_id }),
    )
    .await
    {
        Ok(val) => val,
        Err(publish_err) => {
            if is_transient_publish_error(&publish_err) {
                if let Some(recovered) = verify_publish_after_transient_error(
                    &client,
                    cfg,
                    access_token,
                    ig_account_id,
                    &creation_id,
                    combined_caption,
                    is_carousel,
                )
                .await
                {
                    tracing::warn!(
                        creation_id = %creation_id,
                        ig_media_id = %recovered.ig_media_id,
                        original_error = %publish_err,
                        "Recovered Instagram publish success after transient media_publish error"
                    );
                    return Ok(recovered);
                }
            }
            return Err(publish_err);
        }
    };

    let ig_media_id = publish_res
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| MetaApiError {
            kind: MetaErrorKind::Other,
            code: None,
            subcode: None,
            message: "Meta media_publish did not return published media id".to_string(),
            status_code: None,
        })?
        .to_string();

    // Best-effort permalink fetch
    let permalink = match graph_get(
        &client,
        cfg,
        access_token,
        &ig_media_id,
        &[("fields", "id,permalink")],
    )
    .await
    {
        Ok(meta) => meta
            .get("permalink")
            .and_then(Value::as_str)
            .map(str::to_string),
        Err(err) => {
            tracing::warn!(
                ig_media_id = %ig_media_id,
                code = ?err.code,
                "Best-effort permalink fetch failed after publish"
            );
            None
        }
    };

    Ok(PublishedInstagramMedia {
        ig_media_id,
        permalink,
        creation_id,
        is_carousel,
    })
}

#[derive(Debug, Clone, Default)]
pub struct LiveInstagramWeeklyInsights {
    pub username: Option<String>,
    pub followers_total: Option<i64>,
    pub media_count: Option<i64>,
    pub posts_in_period: i64,
    pub likes: i64,
    pub comments: i64,
    pub reach: Option<i64>,
    pub profile_visits: Option<i64>,
    pub followers_delta: Option<i64>,
    pub top_post_title: Option<String>,
    pub top_post_permalink: Option<String>,
    pub top_post_interactions: i64,
}

/// Best-effort live Instagram weekly metrics via Unified Login (`graph.facebook.com`).
/// Gracefully skips account insights if `instagram_manage_insights` permission is not granted.
pub async fn fetch_weekly_media_insights(
    cfg: &MetaInstagramConfig,
    ig_account_id: &str,
    access_token: &str,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
) -> Result<LiveInstagramWeeklyInsights, MetaApiError> {
    let client = build_http_client()?;
    let profile = fetch_account_profile(&client, cfg, access_token, ig_account_id).await?;

    let mut out = LiveInstagramWeeklyInsights {
        username: profile.username,
        followers_total: profile.followers_count,
        media_count: profile.media_count,
        ..Default::default()
    };

    // Recent media metrics
    let media_path = format!("{ig_account_id}/media");
    if let Ok(media_body) = graph_get(
        &client,
        cfg,
        access_token,
        &media_path,
        &[
            (
                "fields",
                "id,caption,media_type,permalink,timestamp,like_count,comments_count",
            ),
            ("limit", "25"),
        ],
    )
    .await
    {
        if let Some(items) = media_body.get("data").and_then(Value::as_array) {
            for item in items {
                let in_window = item
                    .get("timestamp")
                    .and_then(Value::as_str)
                    .and_then(parse_meta_timestamp)
                    .map(|utc| utc >= since && utc <= until)
                    .unwrap_or(false);
                if !in_window {
                    continue;
                }
                let likes = item.get("like_count").and_then(Value::as_i64).unwrap_or(0);
                let comments = item
                    .get("comments_count")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let total = likes + comments;
                out.posts_in_period += 1;
                out.likes += likes;
                out.comments += comments;
                if total >= out.top_post_interactions {
                    out.top_post_interactions = total;
                    out.top_post_title = item
                        .get("caption")
                        .and_then(Value::as_str)
                        .and_then(|s| s.lines().next())
                        .map(|line| line.chars().take(80).collect::<String>())
                        .filter(|s| !s.trim().is_empty());
                    out.top_post_permalink = item
                        .get("permalink")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                }
            }
        }
    }

    // Best-effort account-level insights (requires instagram_manage_insights)
    let insights_path = format!("{ig_account_id}/insights");
    let since_unix = since.timestamp().to_string();
    let until_unix = until.timestamp().to_string();
    if let Ok(ins_body) = graph_get(
        &client,
        cfg,
        access_token,
        &insights_path,
        &[
            ("metric", "reach,profile_views,follower_count"),
            ("period", "day"),
            ("since", since_unix.as_str()),
            ("until", until_unix.as_str()),
        ],
    )
    .await
    {
        if let Some(series) = ins_body.get("data").and_then(Value::as_array) {
            for metric in series {
                let name = metric.get("name").and_then(Value::as_str).unwrap_or("");
                let sum: i64 = metric
                    .get("values")
                    .and_then(Value::as_array)
                    .map(|vals| {
                        vals.iter()
                            .filter_map(|v| v.get("value").and_then(Value::as_i64))
                            .sum()
                    })
                    .unwrap_or(0);
                match name {
                    "reach" => out.reach = Some(sum),
                    "profile_views" => out.profile_visits = Some(sum),
                    "follower_count" => out.followers_delta = Some(sum),
                    _ => {}
                }
            }
        }
    }

    Ok(out)
}

pub(crate) fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn verify_webhook_signature(app_secret: &str, raw_body: &[u8], header_value: &str) -> bool {
    let Some(sig_hex) = header_value.trim().strip_prefix("sha256=") else {
        return false;
    };
    let Ok(provided) = hex::decode(sig_hex) else {
        return false;
    };
    let Ok(mut mac) = HmacSha256::new_from_slice(app_secret.as_bytes()) else {
        return false;
    };
    mac.update(raw_body);
    let expected = mac.finalize().into_bytes();
    constant_time_eq(&provided, &expected)
}

pub fn parse_and_verify_signed_request(
    app_secret: &str,
    signed_request: &str,
) -> Result<Value, AppError> {
    let (encoded_sig, encoded_payload) = signed_request
        .trim()
        .split_once('.')
        .ok_or_else(|| AppError::BadRequest("Malformed signed_request".to_string()))?;

    let provided_sig = URL_SAFE_NO_PAD
        .decode(encoded_sig.trim_end_matches('='))
        .map_err(|_| {
            AppError::BadRequest("Invalid signed_request signature encoding".to_string())
        })?;

    let mut mac = HmacSha256::new_from_slice(app_secret.as_bytes())
        .map_err(|_| AppError::Internal("HMAC initialization failed".to_string()))?;
    mac.update(encoded_payload.as_bytes());
    let expected_sig = mac.finalize().into_bytes();
    if !constant_time_eq(&provided_sig, &expected_sig) {
        return Err(AppError::Unauthorized(
            "Invalid signed_request signature".to_string(),
        ));
    }

    let payload_bytes = URL_SAFE_NO_PAD
        .decode(encoded_payload.trim_end_matches('='))
        .map_err(|_| AppError::BadRequest("Invalid signed_request payload encoding".to_string()))?;
    let payload: Value = serde_json::from_slice(&payload_bytes)
        .map_err(|_| AppError::BadRequest("Invalid signed_request JSON payload".to_string()))?;

    let algorithm = payload
        .get("algorithm")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_uppercase();
    if algorithm != "HMAC-SHA256" {
        return Err(AppError::BadRequest(format!(
            "Unsupported signed_request algorithm: '{algorithm}'"
        )));
    }

    Ok(payload)
}

pub fn hash_identifier(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> Config {
        Config {
            host: "127.0.0.1".to_string(),
            port: 8080,
            database_url: "sqlite::memory:".to_string(),
            jwt_secret: "unit-test-secret-at-least-32-chars-long".to_string(),
            jwt_ttl_hours: 24,
            admin_username: "admin".to_string(),
            admin_password: Some("pw".to_string()),
            cors_allowed_origins: vec!["http://localhost:5173".to_string()],
            storage_kind: crate::config::StorageKind::Local,
            local_storage_dir: "./data/uploads".to_string(),
            public_media_base_url: "https://cdn.diformat.id".to_string(),
            r2: None,
            max_slide_bytes: 1024 * 1024,
            max_slides_per_carousel: 20,
            max_body_bytes: 10 * 1024 * 1024,
            claim_lease_seconds: 900,
            llm_base_url: None,
            llm_api_key: None,
            llm_model: "gpt-4o-mini".to_string(),
            public_intake_rate_limit_per_hour: 20,
            meta_instagram: MetaInstagramConfig {
                app_id: Some("123456".to_string()),
                app_secret: Some("super-secret".to_string()),
                unified_login_config_id: Some("987654321".to_string()),
                oauth_redirect_uri: Some(
                    "https://api.diformat.id/api/v1/integrations/instagram/oauth/callback"
                        .to_string(),
                ),
                token_encryption_key: Some("encryption-key-override".to_string()),
                ..MetaInstagramConfig::default()
            },
            rate_limits: Default::default(),
            marketing_schedule: Default::default(),
            telegram: Default::default(),
        }
    }

    #[test]
    fn encrypt_decrypt_token_roundtrip_and_tamper() {
        let cfg = test_config();
        let token = "EAABwzLixnjYBO1234567890_unified_login_suat";
        let encrypted = encrypt_token(&cfg, token).unwrap();
        assert!(encrypted.starts_with(TOKEN_CIPHER_PREFIX));
        assert!(!encrypted.contains(token));
        assert_eq!(decrypt_token(&cfg, &encrypted).unwrap(), token);

        let mut tampered = encrypted.clone();
        tampered.pop();
        tampered.push(if encrypted.ends_with('A') { 'B' } else { 'A' });
        assert!(decrypt_token(&cfg, &tampered).is_err());
    }

    #[test]
    fn unified_login_url_uses_config_id_and_omits_scope() {
        let cfg = test_config();
        let url_str =
            build_unified_login_url(&cfg.meta_instagram, "state_xyz", true, true).unwrap();
        let parsed = Url::parse(&url_str).unwrap();
        let params: std::collections::HashMap<String, String> =
            parsed.query_pairs().into_owned().collect();

        assert_eq!(params.get("client_id").map(String::as_str), Some("123456"));
        assert_eq!(
            params.get("config_id").map(String::as_str),
            Some("987654321")
        );
        assert_eq!(
            params.get("response_type").map(String::as_str),
            Some("code")
        );
        assert_eq!(params.get("state").map(String::as_str), Some("state_xyz"));
        assert_eq!(params.get("prompt").map(String::as_str), Some("login"));
        assert_eq!(
            params.get("auth_type").map(String::as_str),
            Some("rerequest")
        );
        assert!(!params.contains_key("scope"));
    }

    #[test]
    fn public_https_media_url_validation() {
        assert!(is_public_https_media_url(
            "https://cdn.diformat.id/carousels/1/2.jpg"
        ));
        assert!(!is_public_https_media_url(
            "http://cdn.diformat.id/carousels/1/2.jpg"
        ));
        assert!(!is_public_https_media_url("https://localhost:8080/a.jpg"));
        assert!(!is_public_https_media_url("https://127.0.0.1/a.jpg"));
        assert!(!is_public_https_media_url("https://192.168.1.5/a.jpg"));
        assert!(!is_public_https_media_url("https://10.0.0.2/a.jpg"));
        assert!(!is_public_https_media_url("https://internal/a.jpg"));
        assert!(!is_public_https_media_url("https://[::1]/a.jpg"));
    }

    #[test]
    fn compose_caption_deduplicates_hashtags() {
        let out = compose_instagram_caption(
            "Rapikan laporan PKL #Diformat",
            &[
                "diformat".to_string(),
                "#laporanpkl".to_string(),
                "mahasiswa".to_string(),
            ],
        );
        assert_eq!(
            out,
            "Rapikan laporan PKL #Diformat\n\n#laporanpkl #mahasiswa"
        );
    }

    #[test]
    fn webhook_hmac_verification() {
        let body = br#"{"object":"instagram","entry":[]}"#;
        let mut mac = HmacSha256::new_from_slice(b"my-app-secret").unwrap();
        mac.update(body);
        let sig = format!("sha256={}", hex::encode(mac.finalize().into_bytes()));
        assert!(verify_webhook_signature("my-app-secret", body, &sig));
        assert!(!verify_webhook_signature("wrong-secret", body, &sig));
        assert!(!verify_webhook_signature(
            "my-app-secret",
            body,
            "bad-header"
        ));
    }

    #[test]
    fn signed_request_parse_and_verify() {
        let payload = json!({
            "algorithm": "HMAC-SHA256",
            "user_id": "1234567890"
        });
        let encoded_payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&payload).unwrap());
        let mut mac = HmacSha256::new_from_slice(b"meta-secret").unwrap();
        mac.update(encoded_payload.as_bytes());
        let encoded_sig = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
        let signed = format!("{encoded_sig}.{encoded_payload}");

        let parsed = parse_and_verify_signed_request("meta-secret", &signed).unwrap();
        assert_eq!(
            parsed.get("user_id").and_then(Value::as_str),
            Some("1234567890")
        );
        assert!(parse_and_verify_signed_request("wrong-secret", &signed).is_err());
    }

    #[test]
    fn webhook_verify_token_generation_format() {
        let tok1 = generate_webhook_verify_token();
        let tok2 = generate_webhook_verify_token();
        assert!(tok1.starts_with("dfmt_wh_"));
        assert_eq!(tok1.len(), 40);
        assert!(tok1[8..].chars().all(|c| c.is_ascii_alphanumeric()));
        assert_ne!(tok1, tok2);
    }

    #[test]
    fn parse_meta_timestamp_formats() {
        let no_colon =
            parse_meta_timestamp("2026-12-30T10:15:30+0000").expect("should parse +0000");
        let rfc_z = parse_meta_timestamp("2026-12-30T10:15:30Z").expect("should parse Z");
        let rfc_wib =
            parse_meta_timestamp("2026-12-30T17:15:30+07:00").expect("should parse +07:00");
        assert_eq!(no_colon, rfc_z);
        assert_eq!(rfc_z, rfc_wib);
        assert!(parse_meta_timestamp("not-a-timestamp").is_none());
    }

    #[test]
    fn public_https_media_url_blocks_mapped_cgnat_and_trailing_dot() {
        assert!(!is_public_https_media_url(
            "https://[::ffff:127.0.0.1]/a.jpg"
        ));
        assert!(!is_public_https_media_url("https://100.64.0.1/a.jpg"));
        assert!(!is_public_https_media_url("https://localhost./a.jpg"));
        assert!(is_public_https_media_url(
            "https://cdn.diformat.id/slide.jpg"
        ));
    }
}
