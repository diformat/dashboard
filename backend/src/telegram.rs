use std::{collections::HashSet, time::Duration as StdDuration};

use chrono::{DateTime, Datelike, FixedOffset, Timelike, Utc};
use reqwest::Client;
use serde_json::{json, Value};
use sqlx::SqlitePool;

use crate::{
    error::AppError,
    instagram::decrypt_token,
    models::{
        PermissionGateType, TelegramDetectChatsResponse, TelegramDetectedChat,
        TelegramStatusResponse,
    },
    AppState,
};

pub const ALL_NOTIFY_GATES: &[&str] = &[
    "order_quote",
    "order_outline",
    "order_qa",
    "carousel_publish",
    "research_idea",
    "marketing_weekly_report",
];

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TelegramSettingsRow {
    pub enabled: i64,
    pub bot_token_enc: Option<String>,
    pub bot_username: Option<String>,
    pub chat_ids: String,
    pub notify_gates_json: String,
    pub notify_workplace_notes: i64,
    pub notify_instagram_publish: i64,
    pub dashboard_base_url: Option<String>,
    pub last_sent_at: Option<String>,
    pub last_error: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct EffectiveTelegramConfig {
    pub enabled: bool,
    pub bot_token: Option<String>,
    pub bot_username: Option<String>,
    pub chat_ids: Vec<String>,
    pub notify_gates: Vec<String>,
    pub notify_workplace_notes: bool,
    pub notify_instagram_publish: bool,
    pub dashboard_base_url: String,
    pub api_base_url: String,
    pub has_db_overrides: bool,
    pub last_sent_at: Option<String>,
    pub last_error: Option<String>,
    pub updated_at: Option<String>,
}

impl EffectiveTelegramConfig {
    pub fn is_ready(&self) -> bool {
        self.enabled
            && self
                .bot_token
                .as_deref()
                .map(|t| !t.trim().is_empty())
                .unwrap_or(false)
            && !self.chat_ids.is_empty()
    }

    pub fn to_status_response(&self) -> TelegramStatusResponse {
        let masked = self.bot_token.as_deref().map(mask_bot_token);
        let has_token = masked.is_some();
        TelegramStatusResponse {
            configured: has_token && !self.chat_ids.is_empty(),
            enabled: self.enabled,
            has_bot_token: has_token,
            bot_token_masked: masked,
            bot_username: self.bot_username.clone(),
            chat_ids: self.chat_ids.clone(),
            notify_gates: self.notify_gates.clone(),
            notify_workplace_notes: self.notify_workplace_notes,
            notify_instagram_publish: self.notify_instagram_publish,
            dashboard_base_url: Some(self.dashboard_base_url.clone()),
            has_db_overrides: self.has_db_overrides,
            last_sent_at: self.last_sent_at.clone(),
            last_error: self.last_error.clone(),
            updated_at: self.updated_at.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct TelegramBotInfo {
    pub username: Option<String>,
    pub first_name: Option<String>,
}

pub fn default_notify_gates() -> Vec<String> {
    ALL_NOTIFY_GATES.iter().map(|s| (*s).to_string()).collect()
}

pub fn parse_chat_ids_csv(raw: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for part in raw.split([',', '\n', ';']) {
        let trimmed = part.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    out
}

pub fn validate_chat_id(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::BadRequest(
            "Chat ID tidak boleh kosong".to_string(),
        ));
    }
    let digits = trimmed.strip_prefix('-').unwrap_or(trimmed);
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) || digits.len() > 20 {
        return Err(AppError::BadRequest(format!(
            "Chat ID '{trimmed}' tidak valid. Gunakan angka Telegram Chat ID (misal 123456789 atau -1001234567890)."
        )));
    }
    Ok(trimmed.to_string())
}

pub fn mask_bot_token(token: &str) -> String {
    let trimmed = token.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 14 {
        return "***".to_string();
    }
    let prefix: String = chars[..10].iter().collect();
    let suffix: String = chars[chars.len() - 4..].iter().collect();
    format!("{prefix}...{suffix}")
}

pub fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    let trimmed = input.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let head: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{head}…")
}

pub fn format_wib_datetime(iso: &str) -> String {
    let Ok(parsed) = DateTime::parse_from_rfc3339(iso) else {
        return iso.to_string();
    };
    let Some(wib_offset) = FixedOffset::east_opt(7 * 3600) else {
        return iso.to_string();
    };
    let wib = parsed.with_timezone(&wib_offset);
    let month = match wib.month() {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "Mei",
        6 => "Jun",
        7 => "Jul",
        8 => "Agu",
        9 => "Sep",
        10 => "Okt",
        11 => "Nov",
        12 => "Des",
        _ => "",
    };
    format!(
        "{:02} {month} {}, {:02}:{:02} WIB",
        wib.day(),
        wib.year(),
        wib.hour(),
        wib.minute()
    )
}

pub async fn load_settings_row(pool: &SqlitePool) -> Result<Option<TelegramSettingsRow>, AppError> {
    let row = sqlx::query_as::<_, TelegramSettingsRow>(
        "SELECT enabled, bot_token_enc, bot_username, chat_ids, notify_gates_json, \
         notify_workplace_notes, notify_instagram_publish, dashboard_base_url, \
         last_sent_at, last_error, updated_at \
         FROM telegram_settings WHERE id = 1",
    )
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

pub async fn load_effective_telegram_config(
    state: &AppState,
) -> Result<EffectiveTelegramConfig, AppError> {
    let db_row = load_settings_row(&state.pool).await?;
    let env_cfg = &state.config.telegram;

    let default_dashboard_base = env_cfg
        .dashboard_base_url
        .clone()
        .or_else(|| state.config.meta_instagram.frontend_base_url.clone())
        .unwrap_or_else(|| "https://dashboard.diformat.id".to_string());

    if let Some(row) = db_row {
        let bot_token = match row.bot_token_enc.as_deref() {
            Some(enc) if !enc.trim().is_empty() => match decrypt_token(&state.config, enc) {
                Ok(plain) if !plain.trim().is_empty() => Some(plain),
                Ok(_) => env_cfg.bot_token.clone(),
                Err(err) => {
                    tracing::warn!(error = %err, "Failed to decrypt stored Telegram bot token");
                    env_cfg.bot_token.clone()
                }
            },
            _ => env_cfg.bot_token.clone(),
        };

        let db_chats = parse_chat_ids_csv(&row.chat_ids);
        let chat_ids = if !db_chats.is_empty() {
            db_chats
        } else {
            env_cfg.chat_ids.clone()
        };

        let notify_gates: Vec<String> = serde_json::from_str(&row.notify_gates_json)
            .ok()
            .unwrap_or_else(default_notify_gates);

        let dashboard_base_url = row
            .dashboard_base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.trim_end_matches('/').to_string())
            .unwrap_or(default_dashboard_base);

        Ok(EffectiveTelegramConfig {
            enabled: row.enabled != 0,
            bot_token,
            bot_username: row.bot_username,
            chat_ids,
            notify_gates,
            notify_workplace_notes: row.notify_workplace_notes != 0,
            notify_instagram_publish: row.notify_instagram_publish != 0,
            dashboard_base_url,
            api_base_url: env_cfg.api_base_url.clone(),
            has_db_overrides: true,
            last_sent_at: row.last_sent_at,
            last_error: row.last_error,
            updated_at: Some(row.updated_at),
        })
    } else {
        Ok(EffectiveTelegramConfig {
            enabled: env_cfg.enabled,
            bot_token: env_cfg.bot_token.clone(),
            bot_username: None,
            chat_ids: env_cfg.chat_ids.clone(),
            notify_gates: default_notify_gates(),
            notify_workplace_notes: true,
            notify_instagram_publish: true,
            dashboard_base_url: default_dashboard_base.trim_end_matches('/').to_string(),
            api_base_url: env_cfg.api_base_url.clone(),
            has_db_overrides: false,
            last_sent_at: None,
            last_error: None,
            updated_at: None,
        })
    }
}

fn build_http_client() -> Result<Client, String> {
    Client::builder()
        .timeout(StdDuration::from_secs(10))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))
}

fn sanitize_tg_error(raw: &str, bot_token: &str) -> String {
    let trimmed = bot_token.trim();
    let cleaned = if !trimmed.is_empty() {
        raw.replace(trimmed, "[REDACTED]")
    } else {
        raw.to_string()
    };
    truncate_chars(&cleaned, 240)
}

pub fn validate_bot_token(token: &str) -> Result<String, AppError> {
    let trimmed = token.trim();
    let Some((id_part, secret_part)) = trimmed.split_once(':') else {
        return Err(AppError::BadRequest(
            "Format Bot Token Telegram tidak valid (harus '<id>:<token>').".to_string(),
        ));
    };
    if id_part.is_empty() || !id_part.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::BadRequest(
            "Format Bot Token Telegram tidak valid (bagian ID harus angka).".to_string(),
        ));
    }
    if secret_part.len() < 10
        || !secret_part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(AppError::BadRequest(
            "Format Bot Token Telegram tidak valid (mengandung karakter tidak diizinkan)."
                .to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

pub async fn fetch_bot_info(
    api_base_url: &str,
    bot_token: &str,
) -> Result<TelegramBotInfo, AppError> {
    let safe_token = validate_bot_token(bot_token)?;
    let client = build_http_client().map_err(AppError::Internal)?;
    let url = format!(
        "{}/bot{}/getMe",
        api_base_url.trim_end_matches('/'),
        safe_token
    );
    let resp = client.get(&url).send().await.map_err(|e| {
        AppError::BadGateway(format!(
            "Gagal menghubungi Telegram API: {}",
            sanitize_tg_error(&e.to_string(), &safe_token)
        ))
    })?;
    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or_else(|_| json!({}));

    if !status.is_success() || body.get("ok").and_then(Value::as_bool) != Some(true) {
        let desc = body
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("Bot Token Telegram tidak valid");
        let safe_desc = sanitize_tg_error(desc, &safe_token);
        if matches!(status.as_u16(), 401 | 404) {
            return Err(AppError::BadRequest(format!(
                "Bot Token Telegram ditolak: {safe_desc}"
            )));
        }
        return Err(AppError::BadGateway(format!(
            "Telegram getMe gagal ({status}): {safe_desc}"
        )));
    }

    let result = body.get("result").unwrap_or(&Value::Null);
    Ok(TelegramBotInfo {
        username: result
            .get("username")
            .and_then(Value::as_str)
            .map(str::to_string),
        first_name: result
            .get("first_name")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

pub async fn detect_recent_chats(
    api_base_url: &str,
    bot_token: &str,
) -> Result<TelegramDetectChatsResponse, AppError> {
    let safe_token = validate_bot_token(bot_token)?;
    let bot_info = fetch_bot_info(api_base_url, &safe_token).await?;
    let client = build_http_client().map_err(AppError::Internal)?;
    let url = format!(
        "{}/bot{}/getUpdates?offset=-25&limit=25",
        api_base_url.trim_end_matches('/'),
        safe_token
    );
    let resp = client.get(&url).send().await.map_err(|e| {
        AppError::BadGateway(format!(
            "Gagal membaca update bot Telegram: {}",
            sanitize_tg_error(&e.to_string(), &safe_token)
        ))
    })?;
    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or_else(|_| json!({}));

    if status.as_u16() == 409 {
        return Err(AppError::Conflict(
            "Bot ini sedang menggunakan webhook aktif sehingga Auto-Detect (getUpdates) tidak tersedia. Masukkan Chat ID secara manual (bisa cek lewat @userinfobot)."
                .to_string(),
        ));
    }

    if !status.is_success() || body.get("ok").and_then(Value::as_bool) != Some(true) {
        let desc = body
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("Unknown error");
        return Err(AppError::BadGateway(format!(
            "Telegram getUpdates gagal ({status}): {}",
            sanitize_tg_error(desc, &safe_token)
        )));
    }

    let mut seen = HashSet::new();
    let mut chats = Vec::new();
    if let Some(updates) = body.get("result").and_then(Value::as_array) {
        for upd in updates.iter().rev() {
            let msg = upd
                .get("message")
                .or_else(|| upd.get("edited_message"))
                .or_else(|| upd.get("channel_post"))
                .or_else(|| upd.get("my_chat_member"));
            let Some(msg) = msg else { continue };
            let Some(chat) = msg.get("chat") else {
                continue;
            };
            let Some(id_num) = chat.get("id").and_then(Value::as_i64) else {
                continue;
            };
            let chat_id = id_num.to_string();
            if !seen.insert(chat_id.clone()) {
                continue;
            }
            let chat_type = chat
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("private")
                .to_string();
            let title = if let Some(t) = chat
                .get("title")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                t.to_string()
            } else {
                let first = chat.get("first_name").and_then(Value::as_str).unwrap_or("");
                let last = chat.get("last_name").and_then(Value::as_str).unwrap_or("");
                let combined = format!("{first} {last}").trim().to_string();
                if combined.is_empty() {
                    format!("Chat {chat_id}")
                } else {
                    combined
                }
            };
            let username = chat
                .get("username")
                .and_then(Value::as_str)
                .map(str::to_string);
            let last_message_preview = msg
                .get("text")
                .or_else(|| msg.get("caption"))
                .and_then(Value::as_str)
                .map(|s| truncate_chars(s, 80));

            chats.push(TelegramDetectedChat {
                chat_id,
                chat_type,
                title,
                username,
                last_message_preview,
            });
        }
    }

    Ok(TelegramDetectChatsResponse {
        bot_username: bot_info.username,
        bot_first_name: bot_info.first_name,
        chats,
    })
}

pub async fn send_telegram_html_message(
    api_base_url: &str,
    bot_token: &str,
    chat_id: &str,
    html_text: &str,
    button: Option<(&str, &str)>,
) -> Result<(), String> {
    let client = build_http_client()?;
    let url = format!(
        "{}/bot{}/sendMessage",
        api_base_url.trim_end_matches('/'),
        bot_token.trim()
    );

    let mut text = html_text.to_string();
    let mut payload = json!({
        "chat_id": chat_id.trim(),
        "parse_mode": "HTML",
        "disable_web_page_preview": true,
    });

    if let Some((label, link)) = button {
        if crate::instagram::is_public_https_media_url(link) {
            payload["reply_markup"] = json!({
                "inline_keyboard": [[{ "text": label, "url": link }]]
            });
        } else {
            text.push_str(&format!("\n\n🔗 {}", escape_html(link)));
        }
    }
    payload["text"] = Value::String(text);

    let resp = client.post(&url).json(&payload).send().await.map_err(|e| {
        format!(
            "Network error: {}",
            sanitize_tg_error(&e.to_string(), bot_token)
        )
    })?;

    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or_else(|_| json!({}));

    if !status.is_success() || body.get("ok").and_then(Value::as_bool) != Some(true) {
        let desc = body
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("sendMessage rejected");
        return Err(format!(
            "HTTP {status}: {}",
            sanitize_tg_error(desc, bot_token)
        ));
    }

    Ok(())
}

async fn record_delivery_result(pool: &SqlitePool, sent_ok: bool, err_msg: Option<&str>) {
    let now = Utc::now().to_rfc3339();
    if sent_ok {
        if let Some(msg) = err_msg {
            let _ = sqlx::query(
                "UPDATE telegram_settings SET last_sent_at = ?, last_error = ? WHERE id = 1",
            )
            .bind(&now)
            .bind(truncate_chars(msg, 300))
            .execute(pool)
            .await;
        } else {
            let _ = sqlx::query(
                "UPDATE telegram_settings SET last_sent_at = ?, last_error = NULL WHERE id = 1",
            )
            .bind(&now)
            .execute(pool)
            .await;
        }
    } else if let Some(msg) = err_msg {
        let _ = sqlx::query("UPDATE telegram_settings SET last_error = ? WHERE id = 1")
            .bind(truncate_chars(msg, 300))
            .execute(pool)
            .await;
    }
}

pub async fn send_to_all_chats(
    pool: &SqlitePool,
    cfg: &EffectiveTelegramConfig,
    html_text: &str,
    button: Option<(&str, &str)>,
) -> Result<usize, String> {
    let Some(token) = cfg.bot_token.as_deref().filter(|t| !t.trim().is_empty()) else {
        return Err("Bot Token Telegram belum diatur".to_string());
    };
    if cfg.chat_ids.is_empty() {
        return Err("Chat ID tujuan Telegram belum diatur".to_string());
    }

    let mut sent_count = 0usize;
    let mut errors = Vec::new();
    for cid in &cfg.chat_ids {
        match send_telegram_html_message(&cfg.api_base_url, token, cid, html_text, button).await {
            Ok(()) => sent_count += 1,
            Err(err) => {
                tracing::warn!(chat_id = %cid, error = %err, "Telegram notification delivery failed");
                errors.push(format!("{cid}: {err}"));
            }
        }
    }

    if sent_count > 0 {
        let joined_err = (!errors.is_empty()).then(|| errors.join(" | "));
        record_delivery_result(pool, true, joined_err.as_deref()).await;
        if !errors.is_empty() {
            tracing::warn!(
                sent_count,
                failed_count = errors.len(),
                "Partial Telegram notification delivery"
            );
        }
        Ok(sent_count)
    } else {
        let combined = errors.join(" | ");
        record_delivery_result(pool, false, Some(&combined)).await;
        Err(combined)
    }
}

#[allow(clippy::too_many_arguments)]
fn format_permission_message(
    gate_type: PermissionGateType,
    entity_type: &str,
    entity_id: &str,
    title: &str,
    summary: &str,
    payload: &Value,
    created_by: &str,
    dashboard_base_url: &str,
) -> (String, (&'static str, String)) {
    let base = dashboard_base_url.trim_end_matches('/');
    let deep_link = match entity_type {
        "order" => format!("{base}/orders/{entity_id}"),
        "carousel" => format!("{base}/carousels/{entity_id}"),
        "marketing_report" => format!("{base}/marketing?report={entity_id}"),
        "research_idea" => format!("{base}/research"),
        _ => format!("{base}/inbox"),
    };

    let header = match gate_type {
        PermissionGateType::OrderQuote => "📋 <b>[WORKERS · QUOTE]</b> Menunggu ACC",
        PermissionGateType::OrderOutline => "📝 <b>[WORKERS · OUTLINE]</b> Menunggu ACC",
        PermissionGateType::OrderQa => "✅ <b>[QA · DOKUMEN]</b> Menunggu ACC",
        PermissionGateType::CarouselPublish => "🎨 <b>[DESIGNER · CAROUSEL IG]</b> Menunggu ACC",
        PermissionGateType::ResearchIdea => "🧭 <b>[RESEARCHER · IDE KONTEN]</b> Menunggu ACC",
        PermissionGateType::MarketingWeeklyReport => "📈 <b>[MARKETING · WEEKLY]</b> Laporan Baru",
    };

    let mut lines = vec![header.to_string()];

    if entity_type == "order" {
        let str_field = |k: &str| {
            payload
                .get(k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        };
        if let Some(client) = str_field("client_name") {
            let code_suffix = str_field("order_code")
                .map(|c| format!(" (<code>{}</code>)", escape_html(c)))
                .unwrap_or_default();
            lines.push(format!(
                "👤 <b>Klien:</b> {}{}",
                escape_html(client),
                code_suffix
            ));
        }
        if let Some(deadline) = str_field("deadline_at") {
            lines.push(format!(
                "⏰ <b>Deadline:</b> {}",
                escape_html(&format_wib_datetime(deadline))
            ));
        }
        let doc_label = if let Some(docx) = str_field("generated_docx_filename") {
            docx.to_string()
        } else {
            let rtype = str_field("report_type")
                .map(|s| format!("Laporan {}", s.to_ascii_uppercase()))
                .unwrap_or_else(|| "Laporan".to_string());
            match str_field("package_type") {
                Some("paket_lengkap") => format!("{rtype} · Paket Lengkap"),
                Some("paket_rapi") => format!("{rtype} · Paket Rapi"),
                Some(other) => format!("{rtype} · {other}"),
                None => rtype,
            }
        };
        lines.push(format!("📄 <b>Dokumen:</b> {}", escape_html(&doc_label)));
    }

    lines.push(String::new());
    lines.push(format!("<b>{}</b>", escape_html(title)));
    if !summary.trim().is_empty() {
        lines.push(escape_html(&truncate_chars(summary, 320)));
    }
    lines.push(format!("<i>Dari: {}</i>", escape_html(created_by)));

    let btn_label = if entity_type == "order" {
        "Buka Order di Dashboard"
    } else {
        "Buka di Dashboard"
    };

    (lines.join("\n"), (btn_label, deep_link))
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_notify_permission(
    state: AppState,
    gate_type: PermissionGateType,
    entity_type: String,
    entity_id: String,
    title: String,
    summary: String,
    mut payload: Value,
    created_by: String,
) {
    tokio::spawn(async move {
        let Ok(cfg) = load_effective_telegram_config(&state).await else {
            return;
        };
        if !cfg.is_ready() || !cfg.notify_gates.iter().any(|g| g == gate_type.as_str()) {
            return;
        }

        // Enrich order metadata from DB when missing
        if entity_type == "order" {
            let missing =
                payload.get("client_name").is_none() || payload.get("deadline_at").is_none();
            if missing {
                if let Ok(Some((code, client, deadline, rtype, ptype, docx))) = sqlx::query_as::<
                    _,
                    (String, String, String, String, String, Option<String>),
                >(
                    "SELECT order_code, client_name, deadline_at, report_type, package_type, generated_docx_filename \
                     FROM orders WHERE id = ?",
                )
                .bind(&entity_id)
                .fetch_optional(&state.pool)
                .await
                {
                    if !payload.is_object() {
                        payload = json!({});
                    }
                    if let Some(obj) = payload.as_object_mut() {
                        obj.entry("order_code").or_insert_with(|| json!(code));
                        obj.entry("client_name").or_insert_with(|| json!(client));
                        obj.entry("deadline_at").or_insert_with(|| json!(deadline));
                        obj.entry("report_type").or_insert_with(|| json!(rtype));
                        obj.entry("package_type").or_insert_with(|| json!(ptype));
                        obj.entry("generated_docx_filename")
                            .or_insert_with(|| json!(docx));
                    }
                }
            }
        }

        let (html, (btn_label, btn_url)) = format_permission_message(
            gate_type,
            &entity_type,
            &entity_id,
            &title,
            &summary,
            &payload,
            &created_by,
            &cfg.dashboard_base_url,
        );
        let _ = send_to_all_chats(&state.pool, &cfg, &html, Some((btn_label, &btn_url))).await;
    });
}

pub fn spawn_notify_workplace_note(
    state: AppState,
    author_role: String,
    author_label: String,
    content: String,
    created_by_type: String,
) {
    // Avoid self-pinging when Executive posts their own reminder from the dashboard
    if created_by_type == "admin" && author_role == "executive" {
        return;
    }

    tokio::spawn(async move {
        let Ok(cfg) = load_effective_telegram_config(&state).await else {
            return;
        };
        if !cfg.is_ready() || !cfg.notify_workplace_notes {
            return;
        }

        let role_upper = author_role.to_ascii_uppercase();
        let html = format!(
            "📌 <b>[NOTE BOARD · {}]</b>\n{}\n<i>Oleh: {}</i>",
            escape_html(&role_upper),
            escape_html(&truncate_chars(&content, 240)),
            escape_html(&author_label)
        );
        let url = format!("{}/kantor", cfg.dashboard_base_url.trim_end_matches('/'));
        let _ = send_to_all_chats(&state.pool, &cfg, &html, Some(("Buka Note Board", &url))).await;
    });
}

pub fn spawn_notify_instagram_publish(
    state: AppState,
    carousel_id: String,
    success: bool,
    ig_permalink: Option<String>,
    error_msg: Option<String>,
) {
    tokio::spawn(async move {
        let Ok(cfg) = load_effective_telegram_config(&state).await else {
            return;
        };
        if !cfg.is_ready() || !cfg.notify_instagram_publish {
            return;
        }

        let title = sqlx::query_scalar::<_, String>("SELECT title FROM carousels WHERE id = ?")
            .bind(&carousel_id)
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten()
            .unwrap_or_else(|| "Carousel Instagram".to_string());

        let base = cfg.dashboard_base_url.trim_end_matches('/');
        let (html, btn_label, btn_url) = if success {
            let link = ig_permalink
                .filter(|s| s.starts_with("https://"))
                .unwrap_or_else(|| format!("{base}/carousels/{carousel_id}"));
            let label = if link.contains("instagram.com") {
                "Buka di Instagram"
            } else {
                "Buka Carousel"
            };
            (
                format!(
                    "🚀 <b>[INSTAGRAM · PUBLISHED]</b>\n<b>{}</b>\nCarousel berhasil tayang di Instagram.",
                    escape_html(&title)
                ),
                label,
                link,
            )
        } else {
            let err_txt = truncate_chars(error_msg.as_deref().unwrap_or("Unknown error"), 220);
            (
                format!(
                    "⚠️ <b>[INSTAGRAM · PUBLISH GAGAL]</b>\n<b>{}</b>\n<code>{}</code>",
                    escape_html(&title),
                    escape_html(&err_txt)
                ),
                "Cek Carousel",
                format!("{base}/carousels/{carousel_id}"),
            )
        };

        let _ = send_to_all_chats(&state.pool, &cfg, &html, Some((btn_label, &btn_url))).await;
    });
}
