use std::collections::HashSet;

use axum::{extract::State, Json};
use chrono::Utc;
use url::Url;

use crate::{
    auth::Principal,
    error::AppError,
    instagram::encrypt_token,
    models::{
        DetectTelegramChatsRequest, SendTelegramTestRequest, TelegramDetectChatsResponse,
        TelegramStatusResponse, TelegramTestResponse, UpdateTelegramConfigRequest,
    },
    telegram::{
        default_notify_gates, detect_recent_chats, fetch_bot_info, load_effective_telegram_config,
        load_settings_row, parse_chat_ids_csv, send_to_all_chats, validate_chat_id,
        ALL_NOTIFY_GATES,
    },
    AppState,
};

#[utoipa::path(
    get,
    path = "/api/v1/integrations/telegram/status",
    tag = "Telegram Notifications",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Telegram Bot notification status and settings", body = TelegramStatusResponse),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Admin only")
    )
)]
pub async fn get_telegram_status(
    State(state): State<AppState>,
    principal: Principal,
) -> Result<Json<TelegramStatusResponse>, AppError> {
    principal.require_admin()?;
    let cfg = load_effective_telegram_config(&state).await?;
    Ok(Json(cfg.to_status_response()))
}

#[utoipa::path(
    put,
    path = "/api/v1/integrations/telegram/config",
    tag = "Telegram Notifications",
    security(("bearer_auth" = [])),
    request_body = UpdateTelegramConfigRequest,
    responses(
        (status = 200, description = "Updated Telegram Bot notification settings", body = TelegramStatusResponse),
        (status = 400, description = "Invalid bot token, chat ID, or settings"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Admin only")
    )
)]
pub async fn update_telegram_config(
    State(state): State<AppState>,
    principal: Principal,
    Json(payload): Json<UpdateTelegramConfigRequest>,
) -> Result<Json<TelegramStatusResponse>, AppError> {
    principal.require_admin()?;
    let (_, _, actor_label) = principal.actor_tuple();
    let existing = load_settings_row(&state.pool).await?;

    let enabled = payload.enabled.unwrap_or_else(|| {
        existing
            .as_ref()
            .map(|r| r.enabled != 0)
            .unwrap_or(state.config.telegram.enabled)
    });

    let (bot_token_enc, bot_username) = if payload.clear_bot_token.unwrap_or(false) {
        (None, None)
    } else if let Some(raw_token) = payload
        .bot_token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !raw_token.contains(':') || raw_token.chars().any(char::is_whitespace) {
            return Err(AppError::BadRequest(
                "Format Bot Token Telegram tidak valid (contoh: 123456789:AAH...).".to_string(),
            ));
        }
        let bot_info = fetch_bot_info(&state.config.telegram.api_base_url, raw_token).await?;
        let encrypted = encrypt_token(&state.config, raw_token)?;
        (Some(encrypted), bot_info.username)
    } else {
        (
            existing.as_ref().and_then(|r| r.bot_token_enc.clone()),
            existing.as_ref().and_then(|r| r.bot_username.clone()),
        )
    };

    let chat_ids_csv = if let Some(list) = payload.chat_ids {
        let mut seen = HashSet::new();
        let mut validated = Vec::new();
        for item in list {
            for part in parse_chat_ids_csv(&item) {
                let cid = validate_chat_id(&part)?;
                if seen.insert(cid.clone()) {
                    validated.push(cid);
                }
            }
        }
        validated.join(",")
    } else {
        existing
            .as_ref()
            .map(|r| r.chat_ids.clone())
            .unwrap_or_else(|| state.config.telegram.chat_ids.join(","))
    };

    let notify_gates_vec: Vec<String> = if let Some(gates) = payload.notify_gates {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for g in gates {
            let norm = g.trim().to_ascii_lowercase();
            if norm.is_empty() {
                continue;
            }
            if !ALL_NOTIFY_GATES.contains(&norm.as_str()) {
                return Err(AppError::BadRequest(format!(
                    "Gate notifikasi '{norm}' tidak dikenal"
                )));
            }
            if seen.insert(norm.clone()) {
                out.push(norm);
            }
        }
        out
    } else if let Some(ref r) = existing {
        serde_json::from_str(&r.notify_gates_json).unwrap_or_else(|_| default_notify_gates())
    } else {
        default_notify_gates()
    };
    let notify_gates_json =
        serde_json::to_string(&notify_gates_vec).unwrap_or_else(|_| "[]".to_string());

    let notify_workplace_notes = payload.notify_workplace_notes.unwrap_or_else(|| {
        existing
            .as_ref()
            .map(|r| r.notify_workplace_notes != 0)
            .unwrap_or(true)
    });
    let notify_instagram_publish = payload.notify_instagram_publish.unwrap_or_else(|| {
        existing
            .as_ref()
            .map(|r| r.notify_instagram_publish != 0)
            .unwrap_or(true)
    });

    let dashboard_base_url = if let Some(raw_url) = payload.dashboard_base_url {
        let trimmed = raw_url.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            None
        } else {
            let parsed = Url::parse(trimmed).map_err(|_| {
                AppError::BadRequest("Dashboard Base URL bukan URL yang valid".to_string())
            })?;
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err(AppError::BadRequest(
                    "Dashboard Base URL harus memakai http:// atau https://".to_string(),
                ));
            }
            Some(trimmed.to_string())
        }
    } else {
        existing.as_ref().and_then(|r| r.dashboard_base_url.clone())
    };

    let last_sent_at = existing.as_ref().and_then(|r| r.last_sent_at.clone());
    let last_error = existing.as_ref().and_then(|r| r.last_error.clone());
    let now = Utc::now().to_rfc3339();

    sqlx::query(
        "INSERT INTO telegram_settings \
         (id, enabled, bot_token_enc, bot_username, chat_ids, notify_gates_json, \
          notify_workplace_notes, notify_instagram_publish, dashboard_base_url, \
          last_sent_at, last_error, updated_by, updated_at) \
         VALUES (1, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT(id) DO UPDATE SET \
          enabled = excluded.enabled, \
          bot_token_enc = excluded.bot_token_enc, \
          bot_username = excluded.bot_username, \
          chat_ids = excluded.chat_ids, \
          notify_gates_json = excluded.notify_gates_json, \
          notify_workplace_notes = excluded.notify_workplace_notes, \
          notify_instagram_publish = excluded.notify_instagram_publish, \
          dashboard_base_url = excluded.dashboard_base_url, \
          updated_by = excluded.updated_by, \
          updated_at = excluded.updated_at",
    )
    .bind(if enabled { 1i64 } else { 0i64 })
    .bind(&bot_token_enc)
    .bind(&bot_username)
    .bind(&chat_ids_csv)
    .bind(&notify_gates_json)
    .bind(if notify_workplace_notes { 1i64 } else { 0i64 })
    .bind(if notify_instagram_publish { 1i64 } else { 0i64 })
    .bind(&dashboard_base_url)
    .bind(&last_sent_at)
    .bind(&last_error)
    .bind(&actor_label)
    .bind(&now)
    .execute(&state.pool)
    .await?;

    let effective = load_effective_telegram_config(&state).await?;
    Ok(Json(effective.to_status_response()))
}

#[utoipa::path(
    post,
    path = "/api/v1/integrations/telegram/detect-chats",
    tag = "Telegram Notifications",
    security(("bearer_auth" = [])),
    request_body = Option<DetectTelegramChatsRequest>,
    responses(
        (status = 200, description = "Recently seen Telegram chats for the bot", body = TelegramDetectChatsResponse),
        (status = 400, description = "Missing or invalid bot token"),
        (status = 403, description = "Admin only"),
        (status = 409, description = "Bot has active webhook conflicting with getUpdates")
    )
)]
pub async fn detect_telegram_chats(
    State(state): State<AppState>,
    principal: Principal,
    body: Option<Json<DetectTelegramChatsRequest>>,
) -> Result<Json<TelegramDetectChatsResponse>, AppError> {
    principal.require_admin()?;
    let override_token = body
        .and_then(|Json(b)| b.bot_token)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let token = if let Some(t) = override_token {
        t
    } else {
        let cfg = load_effective_telegram_config(&state).await?;
        cfg.bot_token.ok_or_else(|| {
            AppError::BadRequest(
                "Masukkan Bot Token dari @BotFather terlebih dahulu sebelum deteksi Chat ID."
                    .to_string(),
            )
        })?
    };

    let detected = detect_recent_chats(&state.config.telegram.api_base_url, &token).await?;
    Ok(Json(detected))
}

#[utoipa::path(
    post,
    path = "/api/v1/integrations/telegram/test",
    tag = "Telegram Notifications",
    security(("bearer_auth" = [])),
    request_body = Option<SendTelegramTestRequest>,
    responses(
        (status = 200, description = "Test notification delivered via Telegram Bot", body = TelegramTestResponse),
        (status = 400, description = "Telegram bot is not configured"),
        (status = 403, description = "Admin only"),
        (status = 502, description = "Telegram delivery failed")
    )
)]
pub async fn send_telegram_test(
    State(state): State<AppState>,
    principal: Principal,
    body: Option<Json<SendTelegramTestRequest>>,
) -> Result<Json<TelegramTestResponse>, AppError> {
    principal.require_admin()?;
    let req = body.map(|Json(b)| b).unwrap_or_default();
    let mut cfg = load_effective_telegram_config(&state).await?;

    if cfg.bot_token.is_none() {
        return Err(AppError::BadRequest(
            "Bot Token Telegram belum disimpan. Simpan token terlebih dahulu.".to_string(),
        ));
    }

    if let Some(raw_cid) = req
        .chat_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        cfg.chat_ids = vec![validate_chat_id(raw_cid)?];
    }

    if cfg.chat_ids.is_empty() {
        return Err(AppError::BadRequest(
            "Chat ID tujuan Telegram belum diatur.".to_string(),
        ));
    }

    let custom_msg = req
        .message
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Notifikasi real-time diformat.id aktif! Setiap laporan dari Workers, QA, Designer, Researcher, Marketing, dan Note Board akan langsung masuk ke sini.");

    let html = format!(
        "🔔 <b>[TEST · diformat.id Dashboard]</b>\n{}",
        crate::telegram::escape_html(custom_msg)
    );
    let url = format!("{}/kantor", cfg.dashboard_base_url.trim_end_matches('/'));

    let sent_count = send_to_all_chats(&state.pool, &cfg, &html, Some(("Buka Kantor", &url)))
        .await
        .map_err(|err| AppError::BadGateway(format!("Gagal kirim pesan test Telegram: {err}")))?;

    Ok(Json(TelegramTestResponse {
        ok: true,
        sent_count,
        bot_username: cfg.bot_username,
        message: format!("Pesan test terkirim ke {sent_count} chat Telegram!"),
    }))
}
