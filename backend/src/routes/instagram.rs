use std::collections::HashMap;

use axum::{
    body::to_bytes,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Json,
};
use chrono::{Duration, Utc};
use rand::{distributions::Alphanumeric, Rng};
use serde::Deserialize;
use serde_json::{json, Value};
use url::Url;
use uuid::Uuid;

use crate::{
    auth::Principal,
    config::MetaInstagramConfig,
    db::record_activity,
    error::AppError,
    instagram::{
        build_unified_login_url, compose_instagram_caption, config_summary, decrypt_token,
        discover_accounts_for_token, encrypt_token, ensure_webhook_verify_token,
        evaluate_preflight, exchange_code_for_token, fetch_publishing_limit,
        fetch_single_account_profile, generate_webhook_verify_token, hash_identifier,
        load_effective_meta_config, parse_and_verify_signed_request, publish_to_instagram,
        subscribe_account_webhooks, verify_webhook_signature, ActiveConnectionSnapshot,
        DiscoveredAccount, DiscoveredIdentity, InstagramSettingsRow, MetaErrorKind,
    },
    models::{
        ApiScope, CarouselDetailDto, InstagramConfigSummary, InstagramConnectionDto,
        InstagramPreflightResponse, InstagramQuotaDto, InstagramStatusQuery,
        InstagramStatusResponse, InstagramWebhookEventDto, ManualConnectInstagramRequest,
        ManualConnectInstagramResponse, MetaDataDeletionResponse, MetaDataDeletionStatusResponse,
        PublishCarouselNowRequest, SelectInstagramAccountRequest, StartInstagramOAuthRequest,
        StartInstagramOAuthResponse, SubscribeWebhooksRequest, UpdateInstagramConfigRequest,
    },
    routes::carousels::fetch_carousel_detail_pub,
    AppState,
};

const DEFAULT_WEBHOOK_FIELDS: &[&str] = &["comments", "messages"];

#[derive(sqlx::FromRow)]
struct ConnectionRow {
    id: String,
    ig_account_id: String,
    username: Option<String>,
    name: Option<String>,
    profile_picture_url: Option<String>,
    followers_count: Option<i64>,
    media_count: Option<i64>,
    login_mode: String,
    token_type: String,
    access_token_enc: String,
    token_expires_at: Option<String>,
    client_business_id: Option<String>,
    system_user_id: Option<String>,
    config_id: Option<String>,
    granted_scopes: String,
    permissions_source: String,
    status: String,
    is_active: i64,
    webhook_subscribed: i64,
    webhook_fields: String,
    webhook_checked_at: Option<String>,
    last_error: Option<String>,
    last_verified_at: Option<String>,
    connected_by: String,
    connected_at: String,
    updated_at: String,
}

#[derive(sqlx::FromRow)]
struct WebhookEventRow {
    id: String,
    object_type: String,
    ig_account_id: Option<String>,
    field: Option<String>,
    summary: String,
    received_at: String,
}

#[derive(sqlx::FromRow)]
struct DeletionRow {
    confirmation_code: String,
    status: String,
    affected_connections: i64,
    requested_at: String,
    completed_at: String,
}

fn row_to_dto(row: ConnectionRow) -> InstagramConnectionDto {
    InstagramConnectionDto {
        id: row.id,
        ig_account_id: row.ig_account_id,
        username: row.username,
        name: row.name,
        profile_picture_url: row.profile_picture_url,
        followers_count: row.followers_count,
        media_count: row.media_count,
        login_mode: row.login_mode,
        token_type: row.token_type,
        token_expires_at: row.token_expires_at,
        client_business_id: row.client_business_id,
        system_user_id: row.system_user_id,
        config_id: row.config_id,
        granted_scopes: serde_json::from_str(&row.granted_scopes).unwrap_or_default(),
        permissions_source: row.permissions_source,
        status: row.status,
        is_active: row.is_active != 0,
        webhook_subscribed: row.webhook_subscribed != 0,
        webhook_fields: serde_json::from_str(&row.webhook_fields).unwrap_or_default(),
        webhook_checked_at: row.webhook_checked_at,
        last_error: row.last_error,
        last_verified_at: row.last_verified_at,
        connected_by: row.connected_by,
        connected_at: row.connected_at,
        updated_at: row.updated_at,
    }
}

fn default_frontend_return_url(state: &AppState, meta_cfg: &MetaInstagramConfig) -> String {
    let base = meta_cfg
        .frontend_base_url
        .as_deref()
        .or_else(|| {
            state
                .config
                .cors_allowed_origins
                .iter()
                .find(|o| o.as_str() != "*")
                .map(String::as_str)
        })
        .unwrap_or("http://localhost:5173")
        .trim_end_matches('/');
    format!("{base}/integrations/instagram")
}

fn validate_return_url(
    state: &AppState,
    meta_cfg: &MetaInstagramConfig,
    raw: Option<&str>,
) -> Result<String, AppError> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(default_frontend_return_url(state, meta_cfg));
    };

    let parsed = Url::parse(trimmed)
        .map_err(|_| AppError::BadRequest("return_url bukan URL yang valid".to_string()))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(AppError::BadRequest(
            "return_url harus menggunakan skema http atau https".to_string(),
        ));
    }

    let origin = parsed.origin().ascii_serialization();
    let mut allowed: Vec<String> = state.config.cors_allowed_origins.clone();
    if let Some(ref fe) = meta_cfg.frontend_base_url {
        if let Ok(fe_url) = Url::parse(fe) {
            allowed.push(fe_url.origin().ascii_serialization());
        }
    }

    let is_allowed = allowed
        .iter()
        .any(|o| o != "*" && o.trim_end_matches('/') == origin.as_str());
    if !is_allowed {
        return Err(AppError::BadRequest(
            "return_url origin tidak terdaftar di CORS_ALLOWED_ORIGINS atau FRONTEND_BASE_URL"
                .to_string(),
        ));
    }

    Ok(parsed.to_string())
}

fn build_callback_redirect(return_url: &str, status: &str, message: &str) -> Response {
    let target = match Url::parse(return_url) {
        Ok(mut u) => {
            u.query_pairs_mut()
                .append_pair("ig_status", status)
                .append_pair("ig_message", message);
            u.to_string()
        }
        Err(_) => "/integrations/instagram".to_string(),
    };
    Redirect::temporary(&target).into_response()
}

async fn load_connections(state: &AppState) -> Result<Vec<ConnectionRow>, AppError> {
    let rows = sqlx::query_as::<_, ConnectionRow>(
        "SELECT id, ig_account_id, username, name, profile_picture_url, followers_count, media_count, \
         login_mode, token_type, access_token_enc, token_expires_at, client_business_id, \
         system_user_id, config_id, granted_scopes, permissions_source, status, is_active, \
         webhook_subscribed, webhook_fields, webhook_checked_at, last_error, last_verified_at, \
         connected_by, connected_at, updated_at \
         FROM instagram_connections ORDER BY is_active DESC, updated_at DESC",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(rows)
}

async fn load_connection_by_id(state: &AppState, id: &str) -> Result<ConnectionRow, AppError> {
    sqlx::query_as::<_, ConnectionRow>(
        "SELECT id, ig_account_id, username, name, profile_picture_url, followers_count, media_count, \
         login_mode, token_type, access_token_enc, token_expires_at, client_business_id, \
         system_user_id, config_id, granted_scopes, permissions_source, status, is_active, \
         webhook_subscribed, webhook_fields, webhook_checked_at, last_error, last_verified_at, \
         connected_by, connected_at, updated_at \
         FROM instagram_connections WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Koneksi Instagram tidak ditemukan".to_string()))
}

async fn load_active_connection(state: &AppState) -> Result<Option<ConnectionRow>, AppError> {
    let row = sqlx::query_as::<_, ConnectionRow>(
        "SELECT id, ig_account_id, username, name, profile_picture_url, followers_count, media_count, \
         login_mode, token_type, access_token_enc, token_expires_at, client_business_id, \
         system_user_id, config_id, granted_scopes, permissions_source, status, is_active, \
         webhook_subscribed, webhook_fields, webhook_checked_at, last_error, last_verified_at, \
         connected_by, connected_at, updated_at \
         FROM instagram_connections WHERE is_active = 1 ORDER BY updated_at DESC LIMIT 1",
    )
    .fetch_optional(&state.pool)
    .await?;
    Ok(row)
}

async fn mark_connection_reconnect_required(
    state: &AppState,
    conn_id: &str,
    err_msg: &str,
) -> Result<(), AppError> {
    let now = Utc::now().to_rfc3339();
    sqlx::query(
        "UPDATE instagram_connections SET status = 'reconnect_required', last_error = ?, updated_at = ? WHERE id = ?",
    )
    .bind(err_msg)
    .bind(&now)
    .bind(conn_id)
    .execute(&state.pool)
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn upsert_discovered_connections(
    state: &AppState,
    identity: &DiscoveredIdentity,
    access_token_enc: &str,
    token_type: &str,
    token_expires_at: Option<&str>,
    config_id: Option<&str>,
    connected_by: &str,
    preferred_ig_account_id: Option<&str>,
) -> Result<(Vec<InstagramConnectionDto>, Option<String>, bool), AppError> {
    let now = Utc::now().to_rfc3339();
    let scopes_json =
        serde_json::to_string(&identity.granted_scopes).unwrap_or_else(|_| "[]".to_string());

    let previous_active_ig: Option<(String,)> = sqlx::query_as(
        "SELECT ig_account_id FROM instagram_connections WHERE is_active = 1 LIMIT 1",
    )
    .fetch_optional(&state.pool)
    .await?;
    let previous_active_ig = previous_active_ig.map(|(v,)| v);

    let mut tx = state.pool.begin().await?;
    let mut upserted_ids: Vec<(String, String)> = Vec::new();

    for acc in &identity.accounts {
        let existing: Option<(String,)> =
            sqlx::query_as("SELECT id FROM instagram_connections WHERE ig_account_id = ?")
                .bind(&acc.ig_account_id)
                .fetch_optional(&mut *tx)
                .await?;

        let conn_id = if let Some((existing_id,)) = existing {
            sqlx::query(
                "UPDATE instagram_connections SET \
                 username = ?, name = ?, profile_picture_url = ?, followers_count = ?, media_count = ?, \
                 login_mode = 'unified_login', token_type = ?, access_token_enc = ?, token_expires_at = ?, \
                 client_business_id = ?, system_user_id = ?, config_id = ?, \
                 granted_scopes = ?, permissions_source = ?, status = 'active', last_error = NULL, \
                 last_verified_at = ?, connected_by = ?, updated_at = ? \
                 WHERE id = ?",
            )
            .bind(&acc.username)
            .bind(&acc.name)
            .bind(&acc.profile_picture_url)
            .bind(acc.followers_count)
            .bind(acc.media_count)
            .bind(token_type)
            .bind(access_token_enc)
            .bind(token_expires_at)
            .bind(&identity.client_business_id)
            .bind(&identity.system_user_id)
            .bind(config_id)
            .bind(&scopes_json)
            .bind(identity.permissions_source)
            .bind(&now)
            .bind(connected_by)
            .bind(&now)
            .bind(&existing_id)
            .execute(&mut *tx)
            .await?;
            existing_id
        } else {
            let new_id = Uuid::now_v7().to_string();
            sqlx::query(
                "INSERT INTO instagram_connections ( \
                 id, ig_account_id, username, name, profile_picture_url, followers_count, media_count, \
                 login_mode, token_type, access_token_enc, token_expires_at, client_business_id, \
                 system_user_id, config_id, granted_scopes, permissions_source, status, is_active, \
                 webhook_subscribed, webhook_fields, last_verified_at, connected_by, connected_at, updated_at \
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, 'unified_login', ?, ?, ?, ?, ?, ?, ?, ?, 'active', 0, 0, '[]', ?, ?, ?, ?)",
            )
            .bind(&new_id)
            .bind(&acc.ig_account_id)
            .bind(&acc.username)
            .bind(&acc.name)
            .bind(&acc.profile_picture_url)
            .bind(acc.followers_count)
            .bind(acc.media_count)
            .bind(token_type)
            .bind(access_token_enc)
            .bind(token_expires_at)
            .bind(&identity.client_business_id)
            .bind(&identity.system_user_id)
            .bind(config_id)
            .bind(&scopes_json)
            .bind(identity.permissions_source)
            .bind(&now)
            .bind(connected_by)
            .bind(&now)
            .bind(&now)
            .execute(&mut *tx)
            .await?;
            new_id
        };

        upserted_ids.push((conn_id, acc.ig_account_id.clone()));
    }

    // Smart active selection rule (per Meta Unified Login onboarding best practices):
    // 1. Explicit preferred_ig_account_id if present in discovered accounts
    // 2. Single discovered account -> auto-activate
    // 3. Previously active account still present -> keep it active
    // 4. Multiple new accounts with no clear preference -> require explicit selection in UI
    let chosen_active_id = if let Some(pref) = preferred_ig_account_id {
        upserted_ids
            .iter()
            .find(|(_, ig_id)| ig_id == pref)
            .map(|(cid, _)| cid.clone())
    } else if upserted_ids.len() == 1 {
        Some(upserted_ids[0].0.clone())
    } else if let Some(ref prev_ig) = previous_active_ig {
        upserted_ids
            .iter()
            .find(|(_, ig_id)| ig_id == prev_ig)
            .map(|(cid, _)| cid.clone())
    } else {
        None
    };

    let needs_explicit_selection = chosen_active_id.is_none() && upserted_ids.len() > 1;
    if let Some(ref active_id) = chosen_active_id {
        sqlx::query("UPDATE instagram_connections SET is_active = 0")
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE instagram_connections SET is_active = 1, updated_at = ? WHERE id = ?")
            .bind(&now)
            .bind(active_id)
            .execute(&mut *tx)
            .await?;
    }

    tx.commit().await?;

    let rows = load_connections(state).await?;
    let active_connection_id = rows.iter().find(|r| r.is_active != 0).map(|r| r.id.clone());
    let dtos = rows.into_iter().map(row_to_dto).collect();
    Ok((dtos, active_connection_id, needs_explicit_selection))
}

fn require_read_or_publish(principal: &Principal) -> Result<(), AppError> {
    if principal.require_scope(ApiScope::CarouselsRead).is_ok()
        || principal.require_scope(ApiScope::CarouselsPublish).is_ok()
    {
        Ok(())
    } else {
        Err(AppError::Forbidden(
            "Memerlukan scope 'carousels:read', 'carousels:publish', atau Admin JWT".to_string(),
        ))
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/integrations/instagram/status",
    tag = "Instagram Unified Login",
    security(("bearer_auth" = [])),
    params(InstagramStatusQuery),
    responses(
        (status = 200, description = "Instagram Unified Login status, connections, and optional publishing quota", body = InstagramStatusResponse)
    )
)]
pub async fn get_instagram_status(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<InstagramStatusQuery>,
) -> Result<Json<InstagramStatusResponse>, AppError> {
    require_read_or_publish(&principal)?;
    let is_admin = matches!(principal, Principal::Admin { .. });
    let (_, _, actor_label) = principal.actor_tuple();
    let (meta_cfg, has_db_overrides) = if is_admin {
        ensure_webhook_verify_token(&state, &actor_label).await?
    } else {
        load_effective_meta_config(&state).await?
    };

    let rows = load_connections(&state).await?;
    let active_row = rows.iter().find(|r| r.is_active != 0);
    let active_connection_id = active_row.map(|r| r.id.clone());

    let mut quota: Option<InstagramQuotaDto> = None;
    let mut quota_error: Option<String> = None;

    if query.include_quota.unwrap_or(false) {
        if let Some(active) = active_row {
            if active.status == "active" {
                match decrypt_token(&state.config, &active.access_token_enc) {
                    Ok(token) => {
                        match fetch_publishing_limit(&meta_cfg, &active.ig_account_id, &token).await
                        {
                            Ok(q) => quota = Some(q),
                            Err(err) => {
                                let msg = err.to_string();
                                if err.kind == MetaErrorKind::TokenInvalid {
                                    let _ = mark_connection_reconnect_required(
                                        &state, &active.id, &msg,
                                    )
                                    .await;
                                }
                                quota_error = Some(msg);
                            }
                        }
                    }
                    Err(err) => quota_error = Some(err.to_string()),
                }
            } else {
                quota_error = Some(format!(
                    "Koneksi aktif berstatus '{}' — silakan hubungkan ulang akun.",
                    active.status
                ));
            }
        }
    }

    let event_rows = sqlx::query_as::<_, WebhookEventRow>(
        "SELECT id, object_type, ig_account_id, field, summary, received_at \
         FROM instagram_webhook_events ORDER BY received_at DESC LIMIT 20",
    )
    .fetch_all(&state.pool)
    .await?;

    let recent_webhook_events = event_rows
        .into_iter()
        .map(|e| InstagramWebhookEventDto {
            id: e.id,
            object_type: e.object_type,
            ig_account_id: e.ig_account_id,
            field: e.field,
            summary: e.summary,
            received_at: e.received_at,
        })
        .collect();

    // Reload rows if quota check transitioned status to reconnect_required
    let final_rows = if quota_error.is_some() {
        load_connections(&state).await?
    } else {
        rows
    };

    Ok(Json(InstagramStatusResponse {
        config: config_summary(&meta_cfg, is_admin, has_db_overrides),
        connections: final_rows.into_iter().map(row_to_dto).collect(),
        active_connection_id,
        quota,
        quota_error,
        recent_webhook_events,
    }))
}

#[utoipa::path(
    put,
    path = "/api/v1/integrations/instagram/config",
    tag = "Instagram Unified Login",
    security(("bearer_auth" = [])),
    request_body = UpdateInstagramConfigRequest,
    responses(
        (status = 200, description = "Meta Unified Login and webhook configuration saved to SQLite", body = InstagramConfigSummary),
        (status = 400, description = "Invalid URL or webhook verify token"),
        (status = 403, description = "Admin required")
    )
)]
pub async fn update_instagram_config(
    State(state): State<AppState>,
    principal: Principal,
    Json(payload): Json<UpdateInstagramConfigRequest>,
) -> Result<Json<InstagramConfigSummary>, AppError> {
    principal.require_admin()?;
    let (_, _, actor_label) = principal.actor_tuple();

    if let Some(ref raw_redirect) = payload.oauth_redirect_uri {
        let trimmed = raw_redirect.trim();
        if !trimmed.is_empty() {
            let parsed = Url::parse(trimmed).map_err(|_| {
                AppError::BadRequest("oauth_redirect_uri bukan URL yang valid".to_string())
            })?;
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err(AppError::BadRequest(
                    "oauth_redirect_uri harus menggunakan skema http atau https".to_string(),
                ));
            }
        }
    }

    if let Some(ref raw_fe) = payload.frontend_base_url {
        let trimmed = raw_fe.trim();
        if !trimmed.is_empty() {
            let parsed = Url::parse(trimmed).map_err(|_| {
                AppError::BadRequest("frontend_base_url bukan URL yang valid".to_string())
            })?;
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err(AppError::BadRequest(
                    "frontend_base_url harus menggunakan skema http atau https".to_string(),
                ));
            }
        }
    }

    if let Some(ref raw_tok) = payload.webhook_verify_token {
        let trimmed = raw_tok.trim();
        if !trimmed.is_empty() {
            if trimmed.len() > 256 {
                return Err(AppError::BadRequest(
                    "webhook_verify_token maksimal 256 karakter".to_string(),
                ));
            }
            if trimmed
                .chars()
                .any(|c| c.is_control() || c.is_ascii_whitespace())
            {
                return Err(AppError::BadRequest(
                    "webhook_verify_token tidak boleh mengandung spasi atau karakter kontrol"
                        .to_string(),
                ));
            }
        }
    }

    let existing: Option<InstagramSettingsRow> = sqlx::query_as(
        "SELECT app_id, app_secret_enc, unified_login_config_id, oauth_redirect_uri, \
         webhook_verify_token, frontend_base_url, updated_by, updated_at \
         FROM instagram_settings WHERE id = 1",
    )
    .fetch_optional(&state.pool)
    .await?;

    let merge_opt_text =
        |incoming: Option<String>, current: Option<String>, strip_slash: bool| match incoming {
            None => current,
            Some(s) => {
                let t = s.trim();
                let t = if strip_slash {
                    t.trim_end_matches('/')
                } else {
                    t
                };
                if t.is_empty() {
                    None
                } else {
                    Some(t.to_string())
                }
            }
        };

    let (cur_app_id, cur_secret_enc, cur_cfg_id, cur_redirect, cur_verify_tok, cur_fe_base) =
        match existing {
            Some(r) => (
                r.app_id,
                r.app_secret_enc,
                r.unified_login_config_id,
                r.oauth_redirect_uri,
                r.webhook_verify_token,
                r.frontend_base_url,
            ),
            None => (None, None, None, None, None, None),
        };

    let next_app_id = merge_opt_text(payload.app_id, cur_app_id, false);
    let next_cfg_id = merge_opt_text(payload.unified_login_config_id, cur_cfg_id, false);
    let next_redirect = merge_opt_text(payload.oauth_redirect_uri, cur_redirect, false);
    let next_fe_base = merge_opt_text(payload.frontend_base_url, cur_fe_base, true);

    let next_secret_enc = if payload.clear_app_secret.unwrap_or(false) {
        None
    } else if let Some(raw_secret) = payload
        .app_secret
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(encrypt_token(&state.config, raw_secret)?)
    } else {
        cur_secret_enc
    };

    let next_verify_tok = if payload.regenerate_webhook_verify_token.unwrap_or(false) {
        Some(generate_webhook_verify_token())
    } else {
        merge_opt_text(payload.webhook_verify_token, cur_verify_tok, false)
    };

    let now = Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO instagram_settings \
         (id, app_id, app_secret_enc, unified_login_config_id, oauth_redirect_uri, \
          webhook_verify_token, frontend_base_url, updated_by, updated_at) \
         VALUES (1, ?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT(id) DO UPDATE SET \
          app_id = excluded.app_id, \
          app_secret_enc = excluded.app_secret_enc, \
          unified_login_config_id = excluded.unified_login_config_id, \
          oauth_redirect_uri = excluded.oauth_redirect_uri, \
          webhook_verify_token = excluded.webhook_verify_token, \
          frontend_base_url = excluded.frontend_base_url, \
          updated_by = excluded.updated_by, \
          updated_at = excluded.updated_at",
    )
    .bind(&next_app_id)
    .bind(&next_secret_enc)
    .bind(&next_cfg_id)
    .bind(&next_redirect)
    .bind(&next_verify_tok)
    .bind(&next_fe_base)
    .bind(&actor_label)
    .bind(&now)
    .execute(&state.pool)
    .await?;

    let (meta_cfg, has_db_overrides) = load_effective_meta_config(&state).await?;
    Ok(Json(config_summary(&meta_cfg, true, has_db_overrides)))
}

#[utoipa::path(
    post,
    path = "/api/v1/integrations/instagram/oauth/start",
    tag = "Instagram Unified Login",
    security(("bearer_auth" = [])),
    request_body = Option<StartInstagramOAuthRequest>,
    responses(
        (status = 200, description = "Generated Meta Unified Login authorization URL", body = StartInstagramOAuthResponse),
        (status = 400, description = "Meta Unified Login environment variables missing or invalid return_url")
    )
)]
pub async fn start_instagram_oauth(
    State(state): State<AppState>,
    principal: Principal,
    body: Option<Json<StartInstagramOAuthRequest>>,
) -> Result<Json<StartInstagramOAuthResponse>, AppError> {
    principal.require_admin()?;
    let Principal::Admin { id: admin_id, .. } = principal else {
        return Err(AppError::Forbidden("Admin required".to_string()));
    };

    let (meta_cfg, _) = load_effective_meta_config(&state).await?;
    let req = body.map(|Json(b)| b).unwrap_or_default();
    let return_url = validate_return_url(&state, &meta_cfg, req.return_url.as_deref())?;
    let rerequest = req.rerequest.unwrap_or(false);

    let oauth_state: String = rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(40)
        .map(char::from)
        .collect();

    let authorization_url = build_unified_login_url(&meta_cfg, &oauth_state, true, rerequest)?;

    let now_dt = Utc::now();
    let now = now_dt.to_rfc3339();
    let expires_at = (now_dt + Duration::minutes(15)).to_rfc3339();

    // Opportunistically purge expired OAuth states
    let _ = sqlx::query("DELETE FROM instagram_oauth_states WHERE expires_at <= ?")
        .bind(&now)
        .execute(&state.pool)
        .await;

    sqlx::query(
        "INSERT INTO instagram_oauth_states (state, admin_user_id, return_url, rerequest, created_at, expires_at) \
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&oauth_state)
    .bind(&admin_id)
    .bind(&return_url)
    .bind(if rerequest { 1i64 } else { 0i64 })
    .bind(&now)
    .bind(&expires_at)
    .execute(&state.pool)
    .await?;

    Ok(Json(StartInstagramOAuthResponse {
        authorization_url,
        state: oauth_state,
        expires_at,
    }))
}

#[derive(Debug, Deserialize)]
pub struct OAuthCallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
    pub error_reason: Option<String>,
    pub error_description: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/v1/integrations/instagram/oauth/callback",
    tag = "Instagram Unified Login",
    responses(
        (status = 307, description = "Redirects back to dashboard Integrations page with status query parameters")
    )
)]
pub async fn instagram_oauth_callback(
    State(state): State<AppState>,
    Query(query): Query<OAuthCallbackQuery>,
) -> Response {
    let meta_cfg = load_effective_meta_config(&state)
        .await
        .map(|(cfg, _)| cfg)
        .unwrap_or_else(|_| state.config.meta_instagram.clone());
    let fallback_return = default_frontend_return_url(&state, &meta_cfg);

    let Some(csrf_state) = query.state.as_deref().filter(|s| !s.trim().is_empty()) else {
        return build_callback_redirect(
            &fallback_return,
            "error",
            "Parameter state OAuth tidak ditemukan.",
        );
    };

    let now = Utc::now().to_rfc3339();
    // Single-use atomic state consumption BEFORE exchanging the authorization code
    let stored: Option<(String, String, String)> = match sqlx::query_as(
        "DELETE FROM instagram_oauth_states WHERE state = ? \
         RETURNING admin_user_id, return_url, expires_at",
    )
    .bind(csrf_state)
    .fetch_optional(&state.pool)
    .await
    {
        Ok(v) => v,
        Err(err) => {
            tracing::error!(error = %err, "Failed consuming OAuth state");
            return build_callback_redirect(
                &fallback_return,
                "error",
                "Gagal memvalidasi state OAuth di server.",
            );
        }
    };

    let Some((admin_user_id, return_url, expires_at)) = stored else {
        return build_callback_redirect(
            &fallback_return,
            "error",
            "State OAuth tidak valid atau sudah digunakan.",
        );
    };

    if expires_at <= now {
        return build_callback_redirect(
            &return_url,
            "error",
            "Sesi login Unified Login sudah kedaluwarsa. Silakan coba lagi.",
        );
    }

    if query.error.is_some() || query.error_reason.is_some() {
        let msg = query
            .error_description
            .as_deref()
            .or(query.error_reason.as_deref())
            .or(query.error.as_deref())
            .unwrap_or("Login dibatalkan oleh pengguna.");
        return build_callback_redirect(&return_url, "cancelled", msg);
    }

    let Some(code) = query.code.as_deref().filter(|s| !s.trim().is_empty()) else {
        return build_callback_redirect(
            &return_url,
            "error",
            "Authorization code tidak diterima dari Meta.",
        );
    };

    let exchanged = match exchange_code_for_token(&meta_cfg, code).await {
        Ok(tok) => tok,
        Err(err) => {
            tracing::warn!(error = %err, "Meta Unified Login code exchange failed");
            return build_callback_redirect(&return_url, "error", &err.to_string());
        }
    };

    let identity = match discover_accounts_for_token(&meta_cfg, &exchanged.access_token).await {
        Ok(id) => id,
        Err(err) => {
            tracing::warn!(code = ?err.code, subcode = ?err.subcode, "Unified Login account discovery failed");
            return build_callback_redirect(&return_url, "error", &err.to_string());
        }
    };

    if identity.accounts.is_empty() {
        return build_callback_redirect(
            &return_url,
            "no_accounts",
            "Token valid, namun tidak ada akun Instagram profesional yang dibagikan pada portfolio ini. Pastikan akun bertipe Business/Creator dan sudah dipilih saat login.",
        );
    }

    let enc = match encrypt_token(&state.config, &exchanged.access_token) {
        Ok(v) => v,
        Err(err) => {
            tracing::error!(error = %err, "Failed encrypting SUAT token");
            return build_callback_redirect(
                &return_url,
                "error",
                "Gagal mengenkripsi access token di server.",
            );
        }
    };
    let expires_iso = exchanged.expires_at.map(|dt| dt.to_rfc3339());
    let config_id = meta_cfg.unified_login_config_id.as_deref();
    let connected_by = format!("admin:{admin_user_id}");

    let (_conns, _active_id, needs_selection) = match upsert_discovered_connections(
        &state,
        &identity,
        &enc,
        &exchanged.token_type,
        expires_iso.as_deref(),
        config_id,
        &connected_by,
        None,
    )
    .await
    {
        Ok(res) => res,
        Err(err) => {
            tracing::error!(error = %err, "Failed persisting Instagram connections");
            return build_callback_redirect(
                &return_url,
                "error",
                "Gagal menyimpan koneksi Instagram ke database.",
            );
        }
    };

    if needs_selection {
        build_callback_redirect(
            &return_url,
            "select_account",
            &format!(
                "{} akun Instagram ditemukan. Pilih akun yang ingin dijadikan aktif.",
                identity.accounts.len()
            ),
        )
    } else {
        build_callback_redirect(
            &return_url,
            "connected",
            &format!(
                "Berhasil terhubung via Instagram API with Unified Login ({} akun ditemukan).",
                identity.accounts.len()
            ),
        )
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/integrations/instagram/manual-connect",
    tag = "Instagram Unified Login",
    security(("bearer_auth" = [])),
    request_body = ManualConnectInstagramRequest,
    responses(
        (status = 200, description = "Connected accounts discovered from System-User Access Token", body = ManualConnectInstagramResponse),
        (status = 400, description = "Empty token or no Instagram accounts shared")
    )
)]
pub async fn manual_connect_instagram(
    State(state): State<AppState>,
    principal: Principal,
    Json(payload): Json<ManualConnectInstagramRequest>,
) -> Result<Json<ManualConnectInstagramResponse>, AppError> {
    principal.require_admin()?;
    let (_, _, actor_label) = principal.actor_tuple();

    let token = payload.access_token.trim();
    if token.is_empty() {
        return Err(AppError::BadRequest(
            "System-user access token wajib diisi".to_string(),
        ));
    }

    let (meta_cfg, _) = load_effective_meta_config(&state).await?;
    let identity = discover_accounts_for_token(&meta_cfg, token)
        .await
        .map_err(AppError::from)?;

    if identity.accounts.is_empty() {
        return Err(AppError::BadRequest(
            "Tidak ada akun Instagram profesional yang ter-assign ke token ini (/me/assigned_instagram_accounts kosong).".to_string(),
        ));
    }

    let enc = encrypt_token(&state.config, token)?;
    let config_id = payload
        .config_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(meta_cfg.unified_login_config_id.as_deref());

    let (connections, active_connection_id, _) = upsert_discovered_connections(
        &state,
        &identity,
        &enc,
        "system_user",
        None,
        config_id,
        &actor_label,
        payload
            .preferred_ig_account_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
    )
    .await?;

    Ok(Json(ManualConnectInstagramResponse {
        discovered_count: identity.accounts.len(),
        connections,
        active_connection_id,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/integrations/instagram/select-account",
    tag = "Instagram Unified Login",
    security(("bearer_auth" = [])),
    request_body = SelectInstagramAccountRequest,
    responses(
        (status = 200, description = "Active Instagram account updated", body = InstagramConnectionDto),
        (status = 404, description = "Connection not found")
    )
)]
pub async fn select_instagram_account(
    State(state): State<AppState>,
    principal: Principal,
    Json(payload): Json<SelectInstagramAccountRequest>,
) -> Result<Json<InstagramConnectionDto>, AppError> {
    principal.require_admin()?;

    let _ = load_connection_by_id(&state, &payload.connection_id).await?;
    let now = Utc::now().to_rfc3339();

    let mut tx = state.pool.begin().await?;
    sqlx::query("UPDATE instagram_connections SET is_active = 0")
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE instagram_connections SET is_active = 1, updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(&payload.connection_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    let updated = load_connection_by_id(&state, &payload.connection_id).await?;
    Ok(Json(row_to_dto(updated)))
}

#[utoipa::path(
    post,
    path = "/api/v1/integrations/instagram/connections/{id}/verify",
    tag = "Instagram Unified Login",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Instagram connection ID")),
    responses(
        (status = 200, description = "Connection verified against Meta Graph API", body = InstagramStatusResponse),
        (status = 404, description = "Connection not found")
    )
)]
pub async fn verify_instagram_connection(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<InstagramStatusResponse>, AppError> {
    principal.require_admin()?;

    let (meta_cfg, has_db_overrides) = load_effective_meta_config(&state).await?;
    let conn = load_connection_by_id(&state, &id).await?;
    let token = decrypt_token(&state.config, &conn.access_token_enc)?;
    let now = Utc::now().to_rfc3339();

    let profile_res = fetch_single_account_profile(&meta_cfg, &conn.ig_account_id, &token).await;
    let profile: DiscoveredAccount = match profile_res {
        Ok(p) => p,
        Err(err) => {
            let msg = err.to_string();
            if err.kind == MetaErrorKind::TokenInvalid {
                mark_connection_reconnect_required(&state, &conn.id, &msg).await?;
            } else {
                sqlx::query(
                    "UPDATE instagram_connections SET last_error = ?, updated_at = ? WHERE id = ?",
                )
                .bind(&msg)
                .bind(&now)
                .bind(&conn.id)
                .execute(&state.pool)
                .await?;
            }
            return Err(err.into());
        }
    };

    let (quota, quota_error) =
        match fetch_publishing_limit(&meta_cfg, &conn.ig_account_id, &token).await {
            Ok(q) => (Some(q), None),
            Err(err) => (None, Some(err.to_string())),
        };

    sqlx::query(
        "UPDATE instagram_connections SET \
         username = COALESCE(?, username), name = COALESCE(?, name), \
         profile_picture_url = COALESCE(?, profile_picture_url), \
         followers_count = COALESCE(?, followers_count), media_count = COALESCE(?, media_count), \
         status = 'active', last_error = NULL, last_verified_at = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(&profile.username)
    .bind(&profile.name)
    .bind(&profile.profile_picture_url)
    .bind(profile.followers_count)
    .bind(profile.media_count)
    .bind(&now)
    .bind(&now)
    .bind(&conn.id)
    .execute(&state.pool)
    .await?;

    let rows = load_connections(&state).await?;
    let active_connection_id = rows.iter().find(|r| r.is_active != 0).map(|r| r.id.clone());
    let event_rows = sqlx::query_as::<_, WebhookEventRow>(
        "SELECT id, object_type, ig_account_id, field, summary, received_at \
         FROM instagram_webhook_events ORDER BY received_at DESC LIMIT 20",
    )
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(InstagramStatusResponse {
        config: config_summary(&meta_cfg, true, has_db_overrides),
        connections: rows.into_iter().map(row_to_dto).collect(),
        active_connection_id,
        quota,
        quota_error,
        recent_webhook_events: event_rows
            .into_iter()
            .map(|e| InstagramWebhookEventDto {
                id: e.id,
                object_type: e.object_type,
                ig_account_id: e.ig_account_id,
                field: e.field,
                summary: e.summary,
                received_at: e.received_at,
            })
            .collect(),
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/integrations/instagram/connections/{id}/subscribe-webhooks",
    tag = "Instagram Unified Login",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Instagram connection ID")),
    request_body = Option<SubscribeWebhooksRequest>,
    responses(
        (status = 200, description = "Webhook subscription updated", body = InstagramConnectionDto),
        (status = 404, description = "Connection not found")
    )
)]
pub async fn subscribe_instagram_webhooks(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    body: Option<Json<SubscribeWebhooksRequest>>,
) -> Result<Json<InstagramConnectionDto>, AppError> {
    principal.require_admin()?;

    let conn = load_connection_by_id(&state, &id).await?;
    let token = decrypt_token(&state.config, &conn.access_token_enc)?;
    let requested_fields = body
        .and_then(|Json(b)| b.fields)
        .filter(|list| !list.is_empty())
        .unwrap_or_else(|| {
            DEFAULT_WEBHOOK_FIELDS
                .iter()
                .map(|s| (*s).to_string())
                .collect()
        });

    let (meta_cfg, _) = load_effective_meta_config(&state).await?;
    let subscribed =
        match subscribe_account_webhooks(&meta_cfg, &conn.ig_account_id, &token, &requested_fields)
            .await
        {
            Ok(fields) => fields,
            Err(err) => {
                if err.kind == MetaErrorKind::TokenInvalid {
                    let _ = mark_connection_reconnect_required(&state, &conn.id, &err.to_string())
                        .await;
                }
                return Err(err.into());
            }
        };

    let now = Utc::now().to_rfc3339();
    let fields_json = serde_json::to_string(&subscribed).unwrap_or_else(|_| "[]".to_string());
    sqlx::query(
        "UPDATE instagram_connections SET webhook_subscribed = 1, webhook_fields = ?, \
         webhook_checked_at = ?, updated_at = ? WHERE id = ?",
    )
    .bind(&fields_json)
    .bind(&now)
    .bind(&now)
    .bind(&conn.id)
    .execute(&state.pool)
    .await?;

    let updated = load_connection_by_id(&state, &id).await?;
    Ok(Json(row_to_dto(updated)))
}

#[utoipa::path(
    delete,
    path = "/api/v1/integrations/instagram/connections/{id}",
    tag = "Instagram Unified Login",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Instagram connection ID")),
    responses(
        (status = 204, description = "Connection disconnected and deleted"),
        (status = 404, description = "Connection not found")
    )
)]
pub async fn delete_instagram_connection(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    principal.require_admin()?;

    let existing = load_connection_by_id(&state, &id).await?;
    let mut tx = state.pool.begin().await?;
    sqlx::query("DELETE FROM instagram_connections WHERE id = ?")
        .bind(&id)
        .execute(&mut *tx)
        .await?;

    // If the deleted connection was active and exactly one connection remains, promote it.
    if existing.is_active != 0 {
        let remaining: Vec<(String,)> = sqlx::query_as(
            "SELECT id FROM instagram_connections WHERE status = 'active' ORDER BY updated_at DESC LIMIT 2",
        )
        .fetch_all(&mut *tx)
        .await?;
        if remaining.len() == 1 {
            let now = Utc::now().to_rfc3339();
            sqlx::query(
                "UPDATE instagram_connections SET is_active = 1, updated_at = ? WHERE id = ?",
            )
            .bind(&now)
            .bind(&remaining[0].0)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/api/v1/carousels/{id}/instagram-preflight",
    tag = "Publishing",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Carousel ID")),
    responses(
        (status = 200, description = "Instagram Unified Login readiness preflight report", body = InstagramPreflightResponse),
        (status = 404, description = "Carousel not found")
    )
)]
pub async fn carousel_instagram_preflight(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<InstagramPreflightResponse>, AppError> {
    require_read_or_publish(&principal)?;

    let detail = fetch_carousel_detail_pub(&state, &id).await?;
    let active_snap = load_active_connection(&state)
        .await?
        .map(|r| ActiveConnectionSnapshot {
            id: r.id,
            ig_account_id: r.ig_account_id,
            username: r.username,
            status: r.status,
        });

    let (meta_cfg, _) = load_effective_meta_config(&state).await?;
    let report = evaluate_preflight(
        &meta_cfg,
        active_snap.as_ref(),
        &detail.carousel.slides,
        &detail.carousel.caption,
        &detail.carousel.hashtags,
    );
    Ok(Json(report))
}

#[utoipa::path(
    post,
    path = "/api/v1/carousels/{id}/publish-now",
    tag = "Publishing",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Carousel ID")),
    request_body = Option<PublishCarouselNowRequest>,
    responses(
        (status = 200, description = "Published directly to Instagram via Unified Login (synchronous mode)", body = CarouselDetailDto),
        (status = 202, description = "Background publish accepted and running (async_mode=true)", body = CarouselDetailDto),
        (status = 400, description = "Preflight validation failed"),
        (status = 409, description = "Carousel is not ready/failed or currently locked")
    )
)]
pub async fn publish_carousel_now(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    body: Option<Json<PublishCarouselNowRequest>>,
) -> Result<(StatusCode, Json<CarouselDetailDto>), AppError> {
    principal.require_scope(ApiScope::CarouselsPublish)?;
    let opts = body.map(|Json(b)| b).unwrap_or_default();

    let (meta_cfg, _) = load_effective_meta_config(&state).await?;
    let detail = fetch_carousel_detail_pub(&state, &id).await?;
    let active_conn = load_active_connection(&state).await?.ok_or_else(|| {
        AppError::BadRequest(
            "Belum ada akun Instagram Unified Login aktif. Hubungkan akun di menu Integrasi → Instagram."
                .to_string(),
        )
    })?;
    let active_snap = ActiveConnectionSnapshot {
        id: active_conn.id.clone(),
        ig_account_id: active_conn.ig_account_id.clone(),
        username: active_conn.username.clone(),
        status: active_conn.status.clone(),
    };

    // Run preflight BEFORE taking publishing lock so fixable issues do not dirty carousel status.
    let preflight = evaluate_preflight(
        &meta_cfg,
        Some(&active_snap),
        &detail.carousel.slides,
        &detail.carousel.caption,
        &detail.carousel.hashtags,
    );
    if !preflight.ready_to_publish {
        return Err(AppError::BadRequest(format!(
            "Preflight Instagram belum lolos: {}",
            preflight.blocking_issues.join(" | ")
        )));
    }

    let access_token = decrypt_token(&state.config, &active_conn.access_token_enc)?;

    if opts.check_quota.unwrap_or(true) {
        if let Ok(q) =
            fetch_publishing_limit(&meta_cfg, &active_conn.ig_account_id, &access_token).await
        {
            if let Some(0) = q.remaining {
                return Err(AppError::TooManyRequests(
                    "Kuota publish 24 jam Instagram sudah habis (remaining=0). Coba lagi nanti."
                        .to_string(),
                ));
            }
        }
    }

    let now_dt = Utc::now();
    let now = now_dt.to_rfc3339();
    let lease_secs = state.config.claim_lease_seconds.clamp(60, 7200);
    let locked_until = (now_dt + Duration::seconds(lease_secs)).to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let lock_token = format!("{actor_label} (unified_login:{})", Uuid::now_v7());

    // Acquire atomic lock from ready, failed, or expired publishing lease.
    let mut tx = state.pool.begin().await?;
    let lock_res = sqlx::query(
        "UPDATE carousels SET status = 'publishing', locked_by = ?, locked_until = ?, last_error = NULL, updated_at = ? \
         WHERE id = ? AND (status IN ('ready', 'failed') OR (status = 'publishing' AND locked_until <= ?))",
    )
    .bind(&lock_token)
    .bind(&locked_until)
    .bind(&now)
    .bind(&id)
    .bind(&now)
    .execute(&mut *tx)
    .await?;

    if lock_res.rows_affected() == 0 {
        return Err(AppError::Conflict(format!(
            "Carousel tidak bisa dipublish langsung dari status '{}'. Ubah status ke 'ready' terlebih dahulu.",
            detail.carousel.status.as_str()
        )));
    }

    record_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        "claimed",
        json!({ "method": "instagram_unified_login", "ig_account_id": active_conn.ig_account_id }),
    )
    .await?;
    tx.commit().await?;

    let combined_caption =
        compose_instagram_caption(&detail.carousel.caption, &detail.carousel.hashtags);

    if opts.async_mode.unwrap_or(false) {
        let bg_state = state.clone();
        let bg_meta_cfg = meta_cfg;
        let bg_conn_id = active_conn.id;
        let bg_ig_account_id = active_conn.ig_account_id;
        let bg_access_token = access_token;
        let bg_slides = detail.carousel.slides;
        let bg_caption = combined_caption;
        let bg_id = id.clone();
        let bg_actor_id = actor_id;
        let bg_actor_label = actor_label;
        let bg_lock_token = lock_token;

        tokio::spawn(async move {
            let outcome = publish_to_instagram(
                &bg_meta_cfg,
                &bg_ig_account_id,
                &bg_access_token,
                &bg_slides,
                &bg_caption,
            )
            .await;
            if let Err(db_err) = finalize_instagram_publish(
                &bg_state,
                &bg_id,
                &bg_lock_token,
                &bg_conn_id,
                &bg_ig_account_id,
                actor_type,
                &bg_actor_id,
                &bg_actor_label,
                &outcome,
            )
            .await
            {
                tracing::error!(
                    carousel_id = %bg_id,
                    error = %db_err,
                    "Failed to persist background Instagram publish result"
                );
            }
        });

        let current = fetch_carousel_detail_pub(&state, &id).await?;
        return Ok((StatusCode::ACCEPTED, Json(current)));
    }

    let outcome = publish_to_instagram(
        &meta_cfg,
        &active_conn.ig_account_id,
        &access_token,
        &detail.carousel.slides,
        &combined_caption,
    )
    .await;
    finalize_instagram_publish(
        &state,
        &id,
        &lock_token,
        &active_conn.id,
        &active_conn.ig_account_id,
        actor_type,
        &actor_id,
        &actor_label,
        &outcome,
    )
    .await?;

    match outcome {
        Ok(_) => Ok((
            StatusCode::OK,
            Json(fetch_carousel_detail_pub(&state, &id).await?),
        )),
        Err(err) => Err(err.into()),
    }
}

#[allow(clippy::too_many_arguments)]
async fn finalize_instagram_publish(
    state: &AppState,
    carousel_id: &str,
    lock_token: &str,
    connection_id: &str,
    ig_account_id: &str,
    actor_type: &str,
    actor_id: &str,
    actor_label: &str,
    outcome: &Result<crate::instagram::PublishedInstagramMedia, crate::instagram::MetaApiError>,
) -> Result<(), AppError> {
    match outcome {
        Ok(published) => {
            let done_at = Utc::now().to_rfc3339();
            let mut tx = state.pool.begin().await?;
            let res = sqlx::query(
                "UPDATE carousels SET status = 'published', ig_post_id = ?, ig_permalink = ?, \
                 locked_by = NULL, locked_until = NULL, last_error = NULL, published_at = ?, updated_at = ? \
                 WHERE id = ? AND status = 'publishing' AND locked_by = ?",
            )
            .bind(&published.ig_media_id)
            .bind(&published.permalink)
            .bind(&done_at)
            .bind(&done_at)
            .bind(carousel_id)
            .bind(lock_token)
            .execute(&mut *tx)
            .await?;

            if res.rows_affected() == 0 {
                tracing::warn!(carousel_id = %carousel_id, "Skipping stale IG publish success finalizer (lock superseded)");
                return Ok(());
            }

            record_activity(
                &mut *tx,
                carousel_id,
                actor_type,
                actor_id,
                actor_label,
                "published",
                json!({
                    "method": "instagram_unified_login",
                    "ig_post_id": published.ig_media_id,
                    "ig_permalink": published.permalink,
                    "ig_account_id": ig_account_id,
                    "creation_id": published.creation_id,
                    "is_carousel": published.is_carousel
                }),
            )
            .await?;
            tx.commit().await?;
            crate::telegram::spawn_notify_instagram_publish(
                state.clone(),
                carousel_id.to_string(),
                true,
                published.permalink.clone(),
                None,
            );
            Ok(())
        }
        Err(err) => {
            let fail_at = Utc::now().to_rfc3339();
            let err_msg = err.to_string();

            if err.kind == MetaErrorKind::TokenInvalid {
                let _ = mark_connection_reconnect_required(state, connection_id, &err_msg).await;
            }

            let mut tx = state.pool.begin().await?;
            let res = sqlx::query(
                "UPDATE carousels SET status = 'failed', last_error = ?, locked_by = NULL, locked_until = NULL, updated_at = ? \
                 WHERE id = ? AND status = 'publishing' AND locked_by = ?",
            )
            .bind(&err_msg)
            .bind(&fail_at)
            .bind(carousel_id)
            .bind(lock_token)
            .execute(&mut *tx)
            .await?;

            if res.rows_affected() == 0 {
                tracing::warn!(carousel_id = %carousel_id, "Skipping stale IG publish failure finalizer (lock superseded)");
                return Ok(());
            }

            record_activity(
                &mut *tx,
                carousel_id,
                actor_type,
                actor_id,
                actor_label,
                "failed",
                json!({
                    "method": "instagram_unified_login",
                    "error": err_msg,
                    "meta_code": err.code,
                    "meta_subcode": err.subcode
                }),
            )
            .await?;
            tx.commit().await?;
            crate::telegram::spawn_notify_instagram_publish(
                state.clone(),
                carousel_id.to_string(),
                false,
                None,
                Some(err_msg),
            );
            Ok(())
        }
    }
}

// ============================================================
// Meta Webhooks & App Review Callbacks (Deauthorize / Deletion)
// ============================================================

#[utoipa::path(
    get,
    path = "/api/v1/webhooks/meta",
    tag = "Meta Webhooks",
    responses(
        (status = 200, description = "Returns raw hub.challenge when hub.verify_token matches"),
        (status = 403, description = "Invalid verify token or mode")
    )
)]
pub async fn verify_meta_webhook(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let (meta_cfg, _) = load_effective_meta_config(&state).await?;
    let expected = meta_cfg.webhook_verify_token.as_deref().ok_or_else(|| {
        AppError::BadRequest("META_WEBHOOK_VERIFY_TOKEN belum dikonfigurasi".to_string())
    })?;

    let mode = params.get("hub.mode").map(String::as_str);
    let token = params.get("hub.verify_token").map(String::as_str);
    let challenge = params.get("hub.challenge").cloned().unwrap_or_default();

    let token_ok = token
        .map(|t| crate::instagram::constant_time_eq(t.as_bytes(), expected.as_bytes()))
        .unwrap_or(false);
    if mode == Some("subscribe") && token_ok {
        Ok((StatusCode::OK, challenge).into_response())
    } else {
        Err(AppError::Forbidden(
            "Webhook verification token tidak cocok".to_string(),
        ))
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/webhooks/meta",
    tag = "Meta Webhooks",
    responses(
        (status = 200, description = "Webhook event verified and recorded"),
        (status = 401, description = "Invalid X-Hub-Signature-256")
    )
)]
pub async fn receive_meta_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    request: Request,
) -> Result<Json<Value>, AppError> {
    let raw_body = to_bytes(request.into_body(), 2 * 1024 * 1024)
        .await
        .map_err(|_| AppError::BadRequest("Gagal membaca payload webhook".to_string()))?;

    let (meta_cfg, _) = load_effective_meta_config(&state).await?;
    let app_secret = meta_cfg
        .app_secret
        .as_deref()
        .ok_or_else(|| AppError::BadRequest("META_APP_SECRET belum dikonfigurasi".to_string()))?;

    let signature = headers
        .get("x-hub-signature-256")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !verify_webhook_signature(app_secret, &raw_body, signature) {
        return Err(AppError::Unauthorized(
            "Signature X-Hub-Signature-256 tidak valid".to_string(),
        ));
    }

    let payload: Value = serde_json::from_slice(&raw_body)
        .map_err(|_| AppError::BadRequest("Payload webhook bukan JSON valid".to_string()))?;

    let object_type = payload
        .get("object")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_string();
    let now = Utc::now().to_rfc3339();

    let mut stored = 0usize;
    if let Some(entries) = payload.get("entry").and_then(Value::as_array) {
        for entry in entries {
            let ig_account_id = entry.get("id").and_then(Value::as_str).map(str::to_string);

            if let Some(changes) = entry.get("changes").and_then(Value::as_array) {
                for change in changes {
                    let field = change
                        .get("field")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    let summary = format!(
                        "{}: {}",
                        field.as_deref().unwrap_or("change"),
                        ig_account_id.as_deref().unwrap_or("-")
                    );
                    sqlx::query(
                        "INSERT INTO instagram_webhook_events (id, object_type, ig_account_id, field, summary, received_at) \
                         VALUES (?, ?, ?, ?, ?, ?)",
                    )
                    .bind(Uuid::now_v7().to_string())
                    .bind(&object_type)
                    .bind(&ig_account_id)
                    .bind(&field)
                    .bind(&summary)
                    .bind(&now)
                    .execute(&state.pool)
                    .await?;
                    stored += 1;
                }
            } else {
                let summary = format!(
                    "event: {} ({})",
                    object_type,
                    ig_account_id.as_deref().unwrap_or("-")
                );
                sqlx::query(
                    "INSERT INTO instagram_webhook_events (id, object_type, ig_account_id, field, summary, received_at) \
                     VALUES (?, ?, ?, ?, ?, ?)",
                )
                .bind(Uuid::now_v7().to_string())
                .bind(&object_type)
                .bind(&ig_account_id)
                .bind::<Option<&str>>(None)
                .bind(&summary)
                .bind(&now)
                .execute(&state.pool)
                .await?;
                stored += 1;
            }
        }
    }

    Ok(Json(json!({ "received": true, "events_stored": stored })))
}

fn extract_signed_request_from_body(
    headers: &HeaderMap,
    raw_body: &[u8],
) -> Result<String, AppError> {
    let ct = headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    if ct.contains("application/json") {
        let val: Value = serde_json::from_slice(raw_body)
            .map_err(|_| AppError::BadRequest("Invalid JSON body".to_string()))?;
        return val
            .get("signed_request")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .ok_or_else(|| AppError::BadRequest("Missing signed_request field".to_string()));
    }

    let text = std::str::from_utf8(raw_body)
        .map_err(|_| AppError::BadRequest("Invalid UTF-8 form body".to_string()))?;
    for (k, v) in url::form_urlencoded::parse(text.as_bytes()) {
        if k == "signed_request" && !v.trim().is_empty() {
            return Ok(v.into_owned());
        }
    }

    Err(AppError::BadRequest(
        "Missing signed_request parameter".to_string(),
    ))
}

#[utoipa::path(
    post,
    path = "/api/v1/webhooks/meta/deauthorize",
    tag = "Meta Webhooks",
    responses(
        (status = 200, description = "Signed deauthorize callback processed"),
        (status = 401, description = "Invalid signed_request signature")
    )
)]
pub async fn meta_deauthorize_callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    request: Request,
) -> Result<Json<Value>, AppError> {
    let raw_body = to_bytes(request.into_body(), 512 * 1024)
        .await
        .map_err(|_| AppError::BadRequest("Gagal membaca body deauthorize".to_string()))?;

    let (meta_cfg, _) = load_effective_meta_config(&state).await?;
    let app_secret = meta_cfg
        .app_secret
        .as_deref()
        .ok_or_else(|| AppError::BadRequest("META_APP_SECRET belum dikonfigurasi".to_string()))?;

    let signed_request = extract_signed_request_from_body(&headers, &raw_body)?;
    let data = parse_and_verify_signed_request(app_secret, &signed_request)?;
    let user_id = data
        .get("user_id")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::BadRequest("signed_request missing user_id".to_string()))?;

    let now = Utc::now().to_rfc3339();
    let res = sqlx::query(
        "UPDATE instagram_connections SET status = 'reconnect_required', \
         last_error = 'Aplikasi dicabut oleh pemilik akun melalui Meta Settings (deauthorize callback).', \
         updated_at = ? WHERE system_user_id = ? OR ig_account_id = ?",
    )
    .bind(&now)
    .bind(user_id)
    .bind(user_id)
    .execute(&state.pool)
    .await?;

    Ok(Json(json!({
        "ok": true,
        "affected_connections": res.rows_affected()
    })))
}

#[utoipa::path(
    post,
    path = "/api/v1/webhooks/meta/data-deletion",
    tag = "Meta Webhooks",
    responses(
        (status = 200, description = "Signed data deletion request executed", body = MetaDataDeletionResponse),
        (status = 401, description = "Invalid signed_request signature")
    )
)]
pub async fn meta_data_deletion_callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    request: Request,
) -> Result<Json<MetaDataDeletionResponse>, AppError> {
    let raw_body = to_bytes(request.into_body(), 512 * 1024)
        .await
        .map_err(|_| AppError::BadRequest("Gagal membaca body data deletion".to_string()))?;

    let (meta_cfg, _) = load_effective_meta_config(&state).await?;
    let app_secret = meta_cfg
        .app_secret
        .as_deref()
        .ok_or_else(|| AppError::BadRequest("META_APP_SECRET belum dikonfigurasi".to_string()))?;

    let signed_request = extract_signed_request_from_body(&headers, &raw_body)?;
    let data = parse_and_verify_signed_request(app_secret, &signed_request)?;
    let user_id = data
        .get("user_id")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::BadRequest("signed_request missing user_id".to_string()))?;

    let now = Utc::now().to_rfc3339();
    let confirmation_code = format!("del_{}", Uuid::now_v7().simple());
    let user_id_hash = hash_identifier(user_id);

    let mut tx = state.pool.begin().await?;
    let deleted = sqlx::query(
        "DELETE FROM instagram_connections WHERE system_user_id = ? OR ig_account_id = ?",
    )
    .bind(user_id)
    .bind(user_id)
    .execute(&mut *tx)
    .await?;

    let affected = deleted.rows_affected() as i64;
    sqlx::query(
        "INSERT INTO meta_data_deletion_requests \
         (confirmation_code, meta_user_id_hash, affected_connections, status, requested_at, completed_at) \
         VALUES (?, ?, ?, 'completed', ?, ?)",
    )
    .bind(&confirmation_code)
    .bind(&user_id_hash)
    .bind(affected)
    .bind(&now)
    .bind(&now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    let base_url = meta_cfg
        .oauth_redirect_uri
        .as_deref()
        .and_then(|u| Url::parse(u).ok())
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_else(|| format!("http://localhost:{}", state.config.port));
    let status_url = format!("{base_url}/api/v1/webhooks/meta/data-deletion/{confirmation_code}");

    Ok(Json(MetaDataDeletionResponse {
        url: status_url,
        confirmation_code,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/webhooks/meta/data-deletion/{code}",
    tag = "Meta Webhooks",
    params(("code" = String, Path, description = "Data deletion confirmation code")),
    responses(
        (status = 200, description = "Non-PII status of a Meta data deletion request", body = MetaDataDeletionStatusResponse),
        (status = 404, description = "Confirmation code not found")
    )
)]
pub async fn get_meta_data_deletion_status(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> Result<Json<MetaDataDeletionStatusResponse>, AppError> {
    let row: DeletionRow = sqlx::query_as(
        "SELECT confirmation_code, status, affected_connections, requested_at, completed_at \
         FROM meta_data_deletion_requests WHERE confirmation_code = ?",
    )
    .bind(&code)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| {
        AppError::NotFound("Kode konfirmasi penghapusan data tidak ditemukan".to_string())
    })?;

    Ok(Json(MetaDataDeletionStatusResponse {
        confirmation_code: row.confirmation_code,
        status: row.status,
        affected_connections: row.affected_connections,
        requested_at: row.requested_at,
        completed_at: row.completed_at,
    }))
}
