use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use axum::{
    extract::FromRequestParts,
    http::{header, request::Parts},
};
use chrono::{Duration, Utc};
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use rand::{distributions::Alphanumeric, Rng};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{error::AppError, models::ApiScope, AppState};

pub const API_KEY_PREFIX: &str = "dfmt_live_";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JwtClaims {
    pub sub: String,
    pub username: String,
    pub typ: String,
    pub exp: usize,
    pub iat: usize,
}

#[derive(Debug, Clone)]
pub enum Principal {
    Admin {
        id: String,
        username: String,
    },
    ApiKey {
        id: String,
        name: String,
        scopes: Vec<ApiScope>,
    },
}

impl Principal {
    pub fn require_admin(&self) -> Result<(), AppError> {
        match self {
            Principal::Admin { .. } => Ok(()),
            Principal::ApiKey { .. } => Err(AppError::Forbidden(
                "This endpoint requires an Admin Bearer token".to_string(),
            )),
        }
    }

    pub fn require_scope(&self, scope: ApiScope) -> Result<(), AppError> {
        match self {
            Principal::Admin { .. } => Ok(()),
            Principal::ApiKey { scopes, .. } => {
                if scopes.contains(&scope) {
                    Ok(())
                } else {
                    Err(AppError::Forbidden(format!(
                        "API key is missing required scope '{}'",
                        scope.as_str()
                    )))
                }
            }
        }
    }

    pub fn require_any_scope(&self, allowed: &[ApiScope]) -> Result<(), AppError> {
        match self {
            Principal::Admin { .. } => Ok(()),
            Principal::ApiKey { scopes, .. } => {
                if allowed.iter().any(|s| scopes.contains(s)) {
                    Ok(())
                } else {
                    let labels: Vec<&str> = allowed.iter().map(|s| s.as_str()).collect();
                    Err(AppError::Forbidden(format!(
                        "API key needs one of scopes: {}",
                        labels.join(", ")
                    )))
                }
            }
        }
    }

    pub fn actor_tuple(&self) -> (&'static str, String, String) {
        match self {
            Principal::Admin { id, username } => ("admin", id.clone(), format!("admin:{username}")),
            Principal::ApiKey { id, name, .. } => ("api_key", id.clone(), format!("key:{name}")),
        }
    }

    pub fn scopes_as_strings(&self) -> Vec<String> {
        match self {
            Principal::Admin { .. } => vec![
                "admin".to_string(),
                ApiScope::CarouselsRead.as_str().to_string(),
                ApiScope::CarouselsWrite.as_str().to_string(),
                ApiScope::CarouselsPublish.as_str().to_string(),
                ApiScope::OrdersRead.as_str().to_string(),
                ApiScope::OrdersWrite.as_str().to_string(),
                ApiScope::ResearchRead.as_str().to_string(),
                ApiScope::ResearchWrite.as_str().to_string(),
                ApiScope::MarketingRead.as_str().to_string(),
                ApiScope::MarketingWrite.as_str().to_string(),
                ApiScope::ScoutRead.as_str().to_string(),
                ApiScope::ScoutWrite.as_str().to_string(),
            ],
            Principal::ApiKey { scopes, .. } => {
                scopes.iter().map(|s| s.as_str().to_string()).collect()
            }
        }
    }
}

impl FromRequestParts<AppState> for Principal {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let auth_header = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| {
                AppError::Unauthorized("Missing Authorization Bearer header".to_string())
            })?;

        let token = auth_header
            .strip_prefix("Bearer ")
            .or_else(|| auth_header.strip_prefix("bearer "))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                AppError::Unauthorized(
                    "Authorization header must use format 'Bearer <token>'".to_string(),
                )
            })?;

        if token.starts_with("dfmt_") {
            authenticate_api_key(state, token).await
        } else {
            authenticate_jwt(state, token).await
        }
    }
}

#[derive(sqlx::FromRow)]
struct ApiKeyAuthRow {
    id: String,
    name: String,
    scopes: String,
    expires_at: Option<String>,
    revoked_at: Option<String>,
}

async fn authenticate_api_key(state: &AppState, raw_key: &str) -> Result<Principal, AppError> {
    let key_hash = hash_api_key(raw_key);
    let now = Utc::now().to_rfc3339();

    let row: Option<ApiKeyAuthRow> = sqlx::query_as(
        "SELECT id, name, scopes, expires_at, revoked_at FROM api_keys WHERE key_hash = ?",
    )
    .bind(&key_hash)
    .fetch_optional(&state.pool)
    .await?;

    let ApiKeyAuthRow {
        id,
        name,
        scopes: scopes_json,
        expires_at,
        revoked_at,
    } = row.ok_or_else(|| AppError::Unauthorized("Invalid API key".to_string()))?;

    if revoked_at.is_some() {
        return Err(AppError::Unauthorized(
            "API key has been revoked".to_string(),
        ));
    }

    if let Some(exp) = expires_at {
        if exp <= now {
            return Err(AppError::Unauthorized("API key has expired".to_string()));
        }
    }

    let scope_strings: Vec<String> = serde_json::from_str(&scopes_json).unwrap_or_default();
    let scopes: Vec<ApiScope> = scope_strings
        .iter()
        .filter_map(|s| ApiScope::parse(s))
        .collect();

    // Best-effort update of last_used_at
    let _ = sqlx::query("UPDATE api_keys SET last_used_at = ? WHERE id = ?")
        .bind(&now)
        .bind(&id)
        .execute(&state.pool)
        .await;

    Ok(Principal::ApiKey { id, name, scopes })
}

async fn authenticate_jwt(state: &AppState, token: &str) -> Result<Principal, AppError> {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.validate_exp = true;

    let token_data = decode::<JwtClaims>(
        token,
        &DecodingKey::from_secret(state.config.jwt_secret.as_bytes()),
        &validation,
    )
    .map_err(|_| AppError::Unauthorized("Invalid or expired Bearer token".to_string()))?;

    let claims = token_data.claims;
    if claims.typ != "admin" {
        return Err(AppError::Unauthorized("Invalid token type".to_string()));
    }

    let exists: Option<(String, String)> =
        sqlx::query_as("SELECT id, username FROM admin_users WHERE id = ?")
            .bind(&claims.sub)
            .fetch_optional(&state.pool)
            .await?;

    let (id, username) = exists
        .ok_or_else(|| AppError::Unauthorized("Admin account no longer exists".to_string()))?;

    Ok(Principal::Admin { id, username })
}

pub fn hash_password(password: &str) -> Result<String, AppError> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| AppError::Internal(format!("Password hashing failed: {e}")))
}

pub fn verify_password(password: &str, password_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(password_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub async fn hash_password_async(password: String) -> Result<String, AppError> {
    tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .map_err(|e| AppError::Internal(format!("Password hashing task failed: {e}")))?
}

pub async fn verify_password_async(password: String, password_hash: String) -> bool {
    tokio::task::spawn_blocking(move || verify_password(&password, &password_hash))
        .await
        .unwrap_or(false)
}

pub fn create_admin_jwt(
    user_id: &str,
    username: &str,
    secret: &str,
    ttl_hours: i64,
) -> Result<(String, String), AppError> {
    let now = Utc::now();
    let expires_at = now + Duration::hours(ttl_hours.max(1));

    let claims = JwtClaims {
        sub: user_id.to_string(),
        username: username.to_string(),
        typ: "admin".to_string(),
        iat: now.timestamp() as usize,
        exp: expires_at.timestamp() as usize,
    };

    let token = encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .map_err(|e| AppError::Internal(format!("JWT signing failed: {e}")))?;

    Ok((token, expires_at.to_rfc3339()))
}

pub fn generate_api_key() -> (String, String, String) {
    let secret_part: String = rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(36)
        .map(char::from)
        .collect();
    let raw_key = format!("{API_KEY_PREFIX}{secret_part}");
    let prefix: String = raw_key.chars().take(API_KEY_PREFIX.len() + 8).collect();
    let key_hash = hash_api_key(&raw_key);
    (raw_key, prefix, key_hash)
}

pub fn hash_api_key(raw_key: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw_key.as_bytes());
    hex::encode(hasher.finalize())
}
