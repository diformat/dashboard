use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::{Duration, Utc};
use uuid::Uuid;

use crate::{
    auth::{generate_api_key, Principal},
    error::AppError,
    models::{ApiKeyDto, CreateApiKeyRequest, CreateApiKeyResponse},
    AppState,
};

#[derive(sqlx::FromRow)]
struct ApiKeyRow {
    id: String,
    name: String,
    key_prefix: String,
    scopes: String,
    created_at: String,
    last_used_at: Option<String>,
    expires_at: Option<String>,
    revoked_at: Option<String>,
}

impl From<ApiKeyRow> for ApiKeyDto {
    fn from(row: ApiKeyRow) -> Self {
        let scopes = serde_json::from_str(&row.scopes).unwrap_or_default();
        Self {
            id: row.id,
            name: row.name,
            key_prefix: row.key_prefix,
            scopes,
            created_at: row.created_at,
            last_used_at: row.last_used_at,
            expires_at: row.expires_at,
            revoked_at: row.revoked_at,
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/api-keys",
    tag = "API Keys",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "List of API keys", body = Vec<ApiKeyDto>),
        (status = 403, description = "Admin only")
    )
)]
pub async fn list_api_keys(
    State(state): State<AppState>,
    principal: Principal,
) -> Result<Json<Vec<ApiKeyDto>>, AppError> {
    principal.require_admin()?;

    let rows: Vec<ApiKeyRow> = sqlx::query_as(
        "SELECT id, name, key_prefix, scopes, created_at, last_used_at, expires_at, revoked_at \
         FROM api_keys ORDER BY created_at DESC",
    )
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(rows.into_iter().map(ApiKeyDto::from).collect()))
}

#[utoipa::path(
    post,
    path = "/api/v1/api-keys",
    tag = "API Keys",
    security(("bearer_auth" = [])),
    request_body = CreateApiKeyRequest,
    responses(
        (status = 201, description = "API key created (raw_key is shown only once)", body = CreateApiKeyResponse),
        (status = 400, description = "Invalid input"),
        (status = 403, description = "Admin only")
    )
)]
pub async fn create_api_key(
    State(state): State<AppState>,
    principal: Principal,
    Json(payload): Json<CreateApiKeyRequest>,
) -> Result<(StatusCode, Json<CreateApiKeyResponse>), AppError> {
    principal.require_admin()?;

    let name = payload.name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("API key name is required".to_string()));
    }
    if payload.scopes.is_empty() {
        return Err(AppError::BadRequest(
            "Select at least one scope for the API key".to_string(),
        ));
    }

    let mut scope_strings: Vec<String> = payload
        .scopes
        .iter()
        .map(|s| s.as_str().to_string())
        .collect();
    scope_strings.sort();
    scope_strings.dedup();
    let scopes_json = serde_json::to_string(&scope_strings)
        .map_err(|e| AppError::Internal(format!("Failed to serialize scopes: {e}")))?;

    let (raw_key, key_prefix, key_hash) = generate_api_key();
    let id = Uuid::now_v7().to_string();
    let now = Utc::now();
    let created_at = now.to_rfc3339();
    let expires_at = match payload.expires_in_days {
        Some(days) if days > 0 => Some((now + Duration::days(days)).to_rfc3339()),
        Some(_) => {
            return Err(AppError::BadRequest(
                "expires_in_days must be greater than zero".to_string(),
            ));
        }
        None => None,
    };

    sqlx::query(
        "INSERT INTO api_keys (id, name, key_prefix, key_hash, scopes, created_at, expires_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(name)
    .bind(&key_prefix)
    .bind(&key_hash)
    .bind(&scopes_json)
    .bind(&created_at)
    .bind(&expires_at)
    .execute(&state.pool)
    .await?;

    let dto = ApiKeyDto {
        id,
        name: name.to_string(),
        key_prefix,
        scopes: scope_strings,
        created_at,
        last_used_at: None,
        expires_at,
        revoked_at: None,
    };

    Ok((
        StatusCode::CREATED,
        Json(CreateApiKeyResponse {
            api_key: dto,
            raw_key,
        }),
    ))
}

#[utoipa::path(
    delete,
    path = "/api/v1/api-keys/{id}",
    tag = "API Keys",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "API key ID")),
    responses(
        (status = 204, description = "API key revoked"),
        (status = 403, description = "Admin only"),
        (status = 404, description = "API key not found")
    )
)]
pub async fn revoke_api_key(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    principal.require_admin()?;

    let now = Utc::now().to_rfc3339();
    let result =
        sqlx::query("UPDATE api_keys SET revoked_at = COALESCE(revoked_at, ?) WHERE id = ?")
            .bind(&now)
            .bind(&id)
            .execute(&state.pool)
            .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("API key not found".to_string()));
    }

    Ok(StatusCode::NO_CONTENT)
}
