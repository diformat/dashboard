use axum::{extract::State, http::HeaderMap, Json};
use chrono::Utc;

use crate::{
    auth::{create_admin_jwt, hash_password_async, verify_password_async, Principal},
    error::AppError,
    models::{ChangePasswordRequest, LoginRequest, LoginResponse, MeResponse, MessageResponse},
    AppState,
};

#[utoipa::path(
    post,
    path = "/api/v1/auth/login",
    tag = "Auth",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Authenticated successfully", body = LoginResponse),
        (status = 401, description = "Invalid credentials"),
        (status = 429, description = "Too many login attempts")
    )
)]
pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<LoginRequest>,
) -> Result<Json<LoginResponse>, AppError> {
    let ip = crate::client_ip_from_headers(&headers);
    if let Err(retry_after_secs) = state.intake_rate_limiter.check_window(
        "admin_login",
        &ip,
        state.config.rate_limits.admin_login_max_attempts,
        state.config.rate_limits.admin_login_window_secs,
    ) {
        return Err(AppError::TooManyRequestsRetry {
            message: format!(
                "Terlalu banyak percobaan login dari IP ini. Silakan coba lagi dalam {retry_after_secs} detik."
            ),
            retry_after_secs,
        });
    }

    let row: Option<(String, String, String)> =
        sqlx::query_as("SELECT id, username, password_hash FROM admin_users WHERE username = ?")
            .bind(payload.username.trim())
            .fetch_optional(&state.pool)
            .await?;

    let (user_id, username, password_hash) =
        row.ok_or_else(|| AppError::Unauthorized("Invalid username or password".to_string()))?;

    if !verify_password_async(payload.password, password_hash).await {
        return Err(AppError::Unauthorized(
            "Invalid username or password".to_string(),
        ));
    }

    let (token, expires_at) = create_admin_jwt(
        &user_id,
        &username,
        &state.config.jwt_secret,
        state.config.jwt_ttl_hours,
    )?;

    Ok(Json(LoginResponse {
        token,
        token_type: "Bearer".to_string(),
        expires_at,
        username,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/auth/me",
    tag = "Auth",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Current principal info", body = MeResponse),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn me(principal: Principal) -> Json<MeResponse> {
    let scopes = principal.scopes_as_strings();
    let (principal_type, id, label) = match principal {
        Principal::Admin { id, username } => ("admin".to_string(), id, username),
        Principal::ApiKey { id, name, .. } => ("api_key".to_string(), id, name),
    };

    Json(MeResponse {
        principal_type,
        id,
        label,
        scopes,
    })
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/change-password",
    tag = "Auth",
    security(("bearer_auth" = [])),
    request_body = ChangePasswordRequest,
    responses(
        (status = 200, description = "Password updated", body = MessageResponse),
        (status = 400, description = "Invalid password"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Admin only")
    )
)]
pub async fn change_password(
    State(state): State<AppState>,
    principal: Principal,
    Json(payload): Json<ChangePasswordRequest>,
) -> Result<Json<MessageResponse>, AppError> {
    principal.require_admin()?;
    let Principal::Admin { id, .. } = principal else {
        unreachable!()
    };

    if payload.new_password.len() < 8 {
        return Err(AppError::BadRequest(
            "New password must be at least 8 characters long".to_string(),
        ));
    }

    let (current_hash,): (String,) =
        sqlx::query_as("SELECT password_hash FROM admin_users WHERE id = ?")
            .bind(&id)
            .fetch_one(&state.pool)
            .await?;

    if !verify_password_async(payload.current_password, current_hash).await {
        return Err(AppError::Unauthorized(
            "Current password is incorrect".to_string(),
        ));
    }

    let new_hash = hash_password_async(payload.new_password).await?;
    let now = Utc::now().to_rfc3339();

    sqlx::query("UPDATE admin_users SET password_hash = ?, updated_at = ? WHERE id = ?")
        .bind(&new_hash)
        .bind(&now)
        .bind(&id)
        .execute(&state.pool)
        .await?;

    Ok(Json(MessageResponse {
        message: "Password updated successfully".to_string(),
    }))
}
