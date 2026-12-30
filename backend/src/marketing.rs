use std::{collections::HashMap, time::Duration as StdDuration};

use chrono::{DateTime, Datelike, Duration, NaiveDate, Timelike, Utc, Weekday};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::{
    config::Config,
    error::AppError,
    instagram::{decrypt_token, fetch_weekly_media_insights},
    llm,
    models::{
        GenerateMarketingReportRequest, MarketingAnalysisPoint, MarketingCategoryMetric,
        MarketingContentHighlight, MarketingDailyPoint, MarketingManualMetricsInput,
        MarketingMetricsSnapshot, MarketingReportStatus, MarketingScheduleStatus,
        MarketingWeeklyReportDto, PermissionGateType,
    },
    routes::permissions::upsert_pending_permission,
    AppState,
};

#[derive(Debug, Clone)]
pub struct GeneratedMarketingAnalysis {
    pub title: String,
    pub executive_summary: String,
    pub short_note: String,
    pub analysis_points: Vec<MarketingAnalysisPoint>,
    pub action_items: Vec<String>,
    pub top_content: Vec<MarketingContentHighlight>,
    pub llm_used: bool,
    pub llm_model: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LlmMarketingOutput {
    title: Option<String>,
    executive_summary: Option<String>,
    short_note: Option<String>,
    analysis_points: Option<Vec<LlmAnalysisPoint>>,
    action_items: Option<Vec<String>>,
    top_content: Option<Vec<LlmContentHighlight>>,
}

#[derive(Debug, Deserialize)]
struct LlmAnalysisPoint {
    area: Option<String>,
    finding: Option<String>,
    impact: Option<String>,
    metric_highlight: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LlmContentHighlight {
    title: Option<String>,
    format: Option<String>,
    metric_label: Option<String>,
    insight: Option<String>,
    permalink: Option<String>,
}

#[derive(sqlx::FromRow)]
pub struct MarketingReportRow {
    pub id: String,
    pub week_label: String,
    pub period_start: String,
    pub period_end: String,
    pub channel: String,
    pub title: String,
    pub executive_summary: String,
    pub short_note: String,
    pub metrics_json: String,
    pub analysis_points_json: String,
    pub action_items_json: String,
    pub top_content_json: String,
    pub data_source: String,
    pub llm_used: i64,
    pub llm_model: Option<String>,
    pub custom_focus: Option<String>,
    pub status: String,
    pub executive_note: Option<String>,
    pub acknowledged_by: Option<String>,
    pub acknowledged_at: Option<String>,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
}

pub fn row_to_dto(row: MarketingReportRow) -> MarketingWeeklyReportDto {
    MarketingWeeklyReportDto {
        id: row.id,
        week_label: row.week_label,
        period_start: row.period_start,
        period_end: row.period_end,
        channel: row.channel,
        title: row.title,
        executive_summary: row.executive_summary,
        short_note: row.short_note,
        metrics: serde_json::from_str(&row.metrics_json).unwrap_or_default(),
        analysis_points: serde_json::from_str(&row.analysis_points_json).unwrap_or_default(),
        action_items: serde_json::from_str(&row.action_items_json).unwrap_or_default(),
        top_content: serde_json::from_str(&row.top_content_json).unwrap_or_default(),
        data_source: row.data_source,
        llm_used: row.llm_used != 0,
        llm_model: row.llm_model,
        custom_focus: row.custom_focus,
        status: MarketingReportStatus::from_db(&row.status),
        executive_note: row.executive_note,
        acknowledged_by: row.acknowledged_by,
        acknowledged_at: row.acknowledged_at,
        created_by: row.created_by,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

pub fn iso_week_label(dt: DateTime<Utc>) -> String {
    let iso = dt.iso_week();
    format!("{}-W{:02}", iso.year(), iso.week())
}

pub fn normalize_channel(raw: Option<&str>) -> String {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("instagram") | Some("ig") => "instagram".to_string(),
        Some("tiktok") => "tiktok".to_string(),
        Some("threads") => "threads".to_string(),
        _ => "all".to_string(),
    }
}

pub fn parse_period_bounds(
    start_raw: Option<&str>,
    end_raw: Option<&str>,
) -> Result<(DateTime<Utc>, DateTime<Utc>), AppError> {
    let end = match end_raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => parse_date_or_rfc3339(raw, true)?,
        None => Utc::now(),
    };
    let start = match start_raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => parse_date_or_rfc3339(raw, false)?,
        None => end - Duration::days(6),
    };
    if start > end {
        return Err(AppError::BadRequest(
            "period_start tidak boleh lebih besar dari period_end".to_string(),
        ));
    }
    Ok((start, end))
}

fn parse_date_or_rfc3339(raw: &str, end_of_day: bool) -> Result<DateTime<Utc>, AppError> {
    if let Ok(dt) = DateTime::parse_from_rfc3339(raw) {
        return Ok(dt.with_timezone(&Utc));
    }
    if let Ok(d) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        let naive = if end_of_day {
            d.and_hms_opt(23, 59, 59)
        } else {
            d.and_hms_opt(0, 0, 0)
        }
        .ok_or_else(|| AppError::BadRequest(format!("Tanggal tidak valid: '{raw}'")))?;
        return Ok(DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc));
    }
    Err(AppError::BadRequest(format!(
        "Format tanggal tidak valid '{raw}': gunakan YYYY-MM-DD atau RFC3339"
    )))
}

fn weekday_from_str(raw: &str) -> Weekday {
    match raw.trim().to_ascii_lowercase().as_str() {
        "tue" | "tuesday" | "selasa" => Weekday::Tue,
        "wed" | "wednesday" | "rabu" => Weekday::Wed,
        "thu" | "thursday" | "kamis" => Weekday::Thu,
        "fri" | "friday" | "jumat" => Weekday::Fri,
        "sat" | "saturday" | "sabtu" => Weekday::Sat,
        "sun" | "sunday" | "minggu" => Weekday::Sun,
        _ => Weekday::Mon,
    }
}

fn weekday_label_id(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "Senin",
        Weekday::Tue => "Selasa",
        Weekday::Wed => "Rabu",
        Weekday::Thu => "Kamis",
        Weekday::Fri => "Jumat",
        Weekday::Sat => "Sabtu",
        Weekday::Sun => "Minggu",
    }
}

pub async fn build_schedule_status(state: &AppState) -> Result<MarketingScheduleStatus, AppError> {
    let cfg = &state.config.marketing_schedule;
    let wd = weekday_from_str(&cfg.weekday);
    let wib_raw = cfg.hour_utc + 7;
    let wib_wd = if wib_raw >= 24 { wd.succ() } else { wd };
    let wib_hour = wib_raw % 24;
    let wib_label = format!("{} {:02}:00 WIB", weekday_label_id(wib_wd), wib_hour);
    let current_week_label = iso_week_label(Utc::now());
    let (count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM marketing_weekly_reports WHERE week_label = ?")
            .bind(&current_week_label)
            .fetch_one(&state.pool)
            .await?;

    Ok(MarketingScheduleStatus {
        enabled: cfg.enabled,
        weekday: cfg.weekday.clone(),
        hour_utc: cfg.hour_utc,
        wib_label,
        current_week_label,
        has_current_week_report: count > 0,
    })
}

pub async fn active_instagram_summary(state: &AppState) -> (bool, Option<String>) {
    let row: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT ig_account_id, username FROM instagram_connections \
         WHERE is_active = 1 AND status = 'active' LIMIT 1",
    )
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten();

    match row {
        Some((ig_id, username)) => (true, username.or(Some(ig_id))),
        None => (false, None),
    }
}

pub async fn collect_weekly_metrics(
    state: &AppState,
    period_start: DateTime<Utc>,
    period_end: DateTime<Utc>,
    channel: &str,
    manual: Option<&MarketingManualMetricsInput>,
) -> Result<(MarketingMetricsSnapshot, String), AppError> {
    let start_iso = period_start.to_rfc3339();
    let end_iso = period_end.to_rfc3339();

    let (posts_created,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM carousels WHERE created_at >= ? AND created_at <= ?")
            .bind(&start_iso)
            .bind(&end_iso)
            .fetch_one(&state.pool)
            .await?;

    type PublishedCarouselRow = (String, Option<String>, Option<String>, Option<String>);
    let published_rows: Vec<PublishedCarouselRow> = sqlx::query_as(
        "SELECT title, category, ig_permalink, published_at FROM carousels \
             WHERE status = 'published' AND published_at IS NOT NULL \
               AND published_at >= ? AND published_at <= ? \
             ORDER BY published_at DESC",
    )
    .bind(&start_iso)
    .bind(&end_iso)
    .fetch_all(&state.pool)
    .await?;
    let mut posts_published = published_rows.len() as i64;

    let status_rows: Vec<(String, i64)> =
        sqlx::query_as("SELECT status, COUNT(*) FROM carousels GROUP BY status")
            .fetch_all(&state.pool)
            .await?;
    let mut carousels_ready = 0;
    let mut carousels_in_review = 0;
    let mut carousels_failed = 0;
    for (st, cnt) in status_rows {
        match st.as_str() {
            "ready" => carousels_ready = cnt,
            "in_review" => carousels_in_review = cnt,
            "failed" => carousels_failed = cnt,
            _ => {}
        }
    }

    let (research_ideas_created,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM research_ideas WHERE created_at >= ? AND created_at <= ?",
    )
    .bind(&start_iso)
    .bind(&end_iso)
    .fetch_one(&state.pool)
    .await?;

    let order_rows: Vec<(String,)> =
        sqlx::query_as("SELECT created_at FROM orders WHERE created_at >= ? AND created_at <= ?")
            .bind(&start_iso)
            .bind(&end_iso)
            .fetch_all(&state.pool)
            .await?;

    let orders_incoming = order_rows.len() as i64;
    let mut daily_orders: HashMap<String, i64> = HashMap::new();
    for (created_at,) in order_rows {
        if let Some(day) = created_at.get(0..10) {
            *daily_orders.entry(day.to_string()).or_insert(0) += 1;
        }
    }

    let completed_rows: Vec<(Option<String>,)> = sqlx::query_as(
        "SELECT quote_estimate_json FROM orders \
         WHERE status = 'completed_acc' \
           AND COALESCE(completed_at, updated_at) >= ? \
           AND COALESCE(completed_at, updated_at) <= ?",
    )
    .bind(&start_iso)
    .bind(&end_iso)
    .fetch_all(&state.pool)
    .await?;

    let orders_completed = completed_rows.len() as i64;
    let mut orders_revenue_idr = 0i64;
    for (quote_json,) in completed_rows {
        if let Some(raw_q) = quote_json {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw_q) {
                orders_revenue_idr += v
                    .get("total_price_idr")
                    .and_then(|n| n.as_i64())
                    .unwrap_or(0);
            }
        }
    }

    // Category distribution across carousels updated/created in period (fallback to all carousels)
    let cat_rows: Vec<(Option<String>, i64)> = sqlx::query_as(
        "SELECT category, COUNT(*) FROM carousels \
         WHERE created_at >= ? AND created_at <= ? GROUP BY category ORDER BY COUNT(*) DESC LIMIT 6",
    )
    .bind(&start_iso)
    .bind(&end_iso)
    .fetch_all(&state.pool)
    .await?;

    let cat_rows = if cat_rows.is_empty() {
        sqlx::query_as::<_, (Option<String>, i64)>(
            "SELECT category, COUNT(*) FROM carousels GROUP BY category ORDER BY COUNT(*) DESC LIMIT 6",
        )
        .fetch_all(&state.pool)
        .await?
    } else {
        cat_rows
    };

    let category_breakdown: Vec<MarketingCategoryMetric> = cat_rows
        .into_iter()
        .map(|(cat, count)| MarketingCategoryMetric {
            category: cat
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Umum".to_string()),
            count,
        })
        .collect();

    let mut daily_posts: HashMap<String, i64> = HashMap::new();
    for (_, _, _, pub_at) in &published_rows {
        if let Some(day) = pub_at.as_deref().and_then(|s| s.get(0..10)) {
            *daily_posts.entry(day.to_string()).or_insert(0) += 1;
        }
    }

    let mut top_post_title = published_rows.first().map(|(t, _, _, _)| t.clone());
    let mut top_post_permalink = published_rows.first().and_then(|(_, _, p, _)| p.clone());

    let mut followers_total: Option<i64> = None;
    let mut followers_delta: Option<i64> = None;
    let mut reach: Option<i64> = None;
    let mut impressions: Option<i64> = None;
    let mut profile_visits: Option<i64> = None;
    let mut likes = 0i64;
    let mut comments = 0i64;
    let mut saves = 0i64;
    let mut shares = 0i64;
    let mut dm_inquiries = 0i64;

    let mut sources = vec!["internal_telemetry".to_string()];

    // Best-effort live Instagram insights via Unified Login connection
    if channel == "all" || channel == "instagram" {
        let active_ig: Option<(String, String)> = sqlx::query_as(
            "SELECT ig_account_id, access_token_enc FROM instagram_connections \
             WHERE is_active = 1 AND status = 'active' LIMIT 1",
        )
        .fetch_optional(&state.pool)
        .await?;

        if let Some((ig_id, enc_tok)) = active_ig {
            if let Ok(access_token) = decrypt_token(&state.config, &enc_tok) {
                let effective_meta_cfg = crate::instagram::load_effective_meta_config(state)
                    .await
                    .map(|(cfg, _)| cfg)
                    .unwrap_or_else(|_| state.config.meta_instagram.clone());
                match fetch_weekly_media_insights(
                    &effective_meta_cfg,
                    &ig_id,
                    &access_token,
                    period_start,
                    period_end,
                )
                .await
                {
                    Ok(ig) => {
                        sources.push("instagram_unified_login".to_string());
                        if ig.posts_in_period > posts_published {
                            posts_published = ig.posts_in_period;
                        }
                        followers_total = ig.followers_total;
                        followers_delta = ig.followers_delta;
                        reach = ig.reach;
                        profile_visits = ig.profile_visits;
                        likes = ig.likes;
                        comments = ig.comments;
                        if ig.top_post_title.is_some() {
                            top_post_title = ig.top_post_title;
                            top_post_permalink = ig.top_post_permalink;
                        }
                    }
                    Err(err) => {
                        tracing::warn!(
                            code = ?err.code,
                            subcode = ?err.subcode,
                            "Best-effort Instagram weekly insights fetch failed; continuing with internal telemetry"
                        );
                    }
                }
            }
        }
    }

    // Apply optional manual cross-platform metrics
    if let Some(m) = manual {
        let mut any_manual = false;
        if let Some(v) = m.followers_total {
            followers_total = Some(v);
            any_manual = true;
        }
        if let Some(v) = m.followers_delta {
            followers_delta = Some(v);
            any_manual = true;
        }
        if let Some(v) = m.reach {
            reach = Some(v);
            any_manual = true;
        }
        if let Some(v) = m.impressions {
            impressions = Some(v);
            any_manual = true;
        }
        if let Some(v) = m.profile_visits {
            profile_visits = Some(v);
            any_manual = true;
        }
        if let Some(v) = m.likes {
            likes = v;
            any_manual = true;
        }
        if let Some(v) = m.comments {
            comments = v;
            any_manual = true;
        }
        if let Some(v) = m.saves {
            saves = v;
            any_manual = true;
        }
        if let Some(v) = m.shares {
            shares = v;
            any_manual = true;
        }
        if let Some(v) = m.dm_inquiries {
            dm_inquiries = v;
            any_manual = true;
        }
        if any_manual {
            sources.push("manual_input".to_string());
        }
    }

    let total_interactions = likes + comments + saves + shares;
    let denom = reach
        .filter(|r| *r > 0)
        .or_else(|| followers_total.filter(|f| *f > 0))
        .unwrap_or(0);
    let engagement_rate_pct = if denom > 0 {
        ((total_interactions as f64 / denom as f64) * 10000.0).round() / 100.0
    } else {
        0.0
    };

    // Build 7-day trend anchored at period_end
    let end_date = period_end.date_naive();
    let mut daily_trend = Vec::with_capacity(7);
    let avg_interactions = if total_interactions > 0 {
        total_interactions / 7
    } else {
        0
    };
    for offset in (0..7).rev() {
        let day = end_date - Duration::days(offset);
        let key = day.format("%Y-%m-%d").to_string();
        let posts = *daily_posts.get(&key).unwrap_or(&0);
        let orders = *daily_orders.get(&key).unwrap_or(&0);
        let est_interactions = if total_interactions == 0 {
            0
        } else if posts > 0 {
            avg_interactions + (total_interactions / 4).max(1)
        } else {
            avg_interactions
        };
        daily_trend.push(MarketingDailyPoint {
            date: key,
            label: day.format("%d/%m").to_string(),
            posts_published: posts,
            orders_received: orders,
            interactions: est_interactions,
        });
    }

    let data_source = sources.join("+");

    Ok((
        MarketingMetricsSnapshot {
            posts_published,
            posts_created,
            carousels_ready,
            carousels_in_review,
            carousels_failed,
            research_ideas_created,
            orders_incoming,
            orders_completed,
            orders_revenue_idr,
            followers_total,
            followers_delta,
            reach,
            impressions,
            profile_visits,
            likes,
            comments,
            saves,
            shares,
            dm_inquiries,
            engagement_rate_pct,
            top_post_title,
            top_post_permalink,
            category_breakdown,
            daily_trend,
        },
        data_source,
    ))
}

#[allow(clippy::too_many_arguments)]
pub async fn generate_marketing_analysis(
    config: &Config,
    metrics: &MarketingMetricsSnapshot,
    week_label: &str,
    period_start: DateTime<Utc>,
    period_end: DateTime<Utc>,
    channel: &str,
    custom_focus: Option<&str>,
    extra_notes: Option<&str>,
) -> GeneratedMarketingAnalysis {
    let fallback = build_deterministic_analysis(
        metrics,
        week_label,
        period_start,
        period_end,
        channel,
        custom_focus,
    );

    if config.llm_base_url.is_none() || config.llm_api_key.is_none() {
        return fallback;
    }

    let sys = "Kamu adalah Kepala Divisi Marketing diformat.id (jasa perapihan & penyusunan laporan PKL, KKN, LPJ untuk pelajar & mahasiswa). \
Tugasmu menyusun laporan mingguan kinerja media sosial untuk Executive/Owner dalam Bahasa Indonesia yang ringkas, berbasis data, hangat, dan langsung ke inti. \
Kembalikan JSON VALID saja dengan schema: \
{\"title\": string, \"executive_summary\": string, \"short_note\": string (1-2 kalimat super singkat untuk owner), \
\"analysis_points\": [{\"area\": string, \"finding\": string, \"impact\": \"positive\"|\"neutral\"|\"warning\", \"metric_highlight\": string|null}], \
\"action_items\": [string], \
\"top_content\": [{\"title\": string, \"format\": string, \"metric_label\": string, \"insight\": string, \"permalink\": string|null}]}. \
Aturan ketat: jangan mengarang angka yang tidak ada di input; jika metrik jangkauan/like 0 atau null, akui secara jujur bahwa data berasal dari telemetri internal / perlu koneksi Instagram Insights atau input manual; \
DILARANG KERAS menggunakan kata 'joki'.";

    let metrics_json = serde_json::to_string_pretty(metrics).unwrap_or_else(|_| "{}".to_string());
    let user = format!(
        "Minggu: {week_label}\nPeriode: {} s/d {}\nKanal: {channel}\nFokus Khusus Executive: {}\nCatatan Tambahan Tim: {}\n\nData Metrik:\n{metrics_json}",
        period_start.format("%Y-%m-%d"),
        period_end.format("%Y-%m-%d"),
        custom_focus.unwrap_or("Evaluasi umum performa konten & konversi order"),
        extra_notes.unwrap_or("-"),
    );

    if let Some(parsed) = llm::complete_json::<LlmMarketingOutput>(config, sys, &user).await {
        let title = parsed
            .title
            .map(|s| sanitize_forbidden_word(&s))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(fallback.title);
        let executive_summary = parsed
            .executive_summary
            .map(|s| sanitize_forbidden_word(&s))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(fallback.executive_summary);
        let short_note = parsed
            .short_note
            .map(|s| sanitize_forbidden_word(&s))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(fallback.short_note);

        let analysis_points = parsed
            .analysis_points
            .map(|list| {
                list.into_iter()
                    .filter_map(|p| {
                        let area = p.area?.trim().to_string();
                        let finding = sanitize_forbidden_word(p.finding?.trim());
                        if area.is_empty() || finding.is_empty() {
                            return None;
                        }
                        let impact = match p
                            .impact
                            .as_deref()
                            .map(|s| s.trim().to_ascii_lowercase())
                            .as_deref()
                        {
                            Some("positive") => "positive",
                            Some("warning") => "warning",
                            _ => "neutral",
                        }
                        .to_string();
                        Some(MarketingAnalysisPoint {
                            area: sanitize_forbidden_word(&area),
                            finding,
                            impact,
                            metric_highlight: p
                                .metric_highlight
                                .map(|m| sanitize_forbidden_word(&m)),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty())
            .unwrap_or(fallback.analysis_points);

        let action_items = parsed
            .action_items
            .map(|list| {
                list.into_iter()
                    .map(|s| sanitize_forbidden_word(s.trim()))
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty())
            .unwrap_or(fallback.action_items);

        let top_content = parsed
            .top_content
            .map(|list| {
                list.into_iter()
                    .filter_map(|c| {
                        let title = sanitize_forbidden_word(c.title?.trim());
                        if title.is_empty() {
                            return None;
                        }
                        Some(MarketingContentHighlight {
                            title,
                            format: c
                                .format
                                .map(|s| sanitize_forbidden_word(&s))
                                .unwrap_or_else(|| "Carousel".to_string()),
                            metric_label: c
                                .metric_label
                                .map(|s| sanitize_forbidden_word(&s))
                                .unwrap_or_else(|| "Sorotan".to_string()),
                            insight: c
                                .insight
                                .map(|s| sanitize_forbidden_word(&s))
                                .unwrap_or_default(),
                            permalink: c.permalink.filter(|s| !s.trim().is_empty()),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty())
            .unwrap_or(fallback.top_content);

        return GeneratedMarketingAnalysis {
            title,
            executive_summary,
            short_note,
            analysis_points,
            action_items,
            top_content,
            llm_used: true,
            llm_model: Some(config.llm_model.clone()),
        };
    }

    fallback
}

fn build_deterministic_analysis(
    m: &MarketingMetricsSnapshot,
    week_label: &str,
    period_start: DateTime<Utc>,
    period_end: DateTime<Utc>,
    channel: &str,
    custom_focus: Option<&str>,
) -> GeneratedMarketingAnalysis {
    let channel_label = match channel {
        "instagram" => "Instagram",
        "tiktok" => "TikTok",
        "threads" => "Threads",
        _ => "Multi-Kanal",
    };

    let title = format!("Ringkasan Marketing {week_label} ({channel_label})");
    let interactions = m.likes + m.comments + m.saves + m.shares;
    let period_txt = format!(
        "{} – {}",
        period_start.format("%d %b"),
        period_end.format("%d %b %Y")
    );

    let reach_part = match m.reach {
        Some(r) if r > 0 => format!(
            "Total jangkauan tercatat {} akun dengan engagement rate {:.2}% ({} total interaksi).",
            r, m.engagement_rate_pct, interactions
        ),
        _ => {
            "Metrik reach/impressions belum tersedia dari API eksternal; angka saat ini berbasis telemetri operasional internal dashboard."
                .to_string()
        }
    };

    let focus_part = custom_focus
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|f| format!(" Fokus review minggu ini: {f}."))
        .unwrap_or_default();

    let executive_summary = format!(
        "Periode {period_txt} ({channel_label}): tim berhasil menayangkan {} konten dari {} draft baru, \
         dengan stok siap tayang {} carousel dan {} sedang menunggu review Executive. {reach_part} \
         Dari sisi dampak bisnis, terdapat {} order masuk ({} selesai ACC, estimasi omzet Rp {}) serta {} ide riset baru dari flywheel.{focus_part}",
        m.posts_published,
        m.posts_created,
        m.carousels_ready,
        m.carousels_in_review,
        m.orders_incoming,
        m.orders_completed,
        format_idr_plain(m.orders_revenue_idr),
        m.research_ideas_created
    );

    let short_note = if m.posts_published >= 3 && m.orders_incoming > 0 {
        format!(
            "Ritme tayang solid ({} post) dan {} order masuk minggu ini — pertahankan konten edukasi format laporan dan bereskan {} antrean review.",
            m.posts_published, m.orders_incoming, m.carousels_in_review
        )
    } else if m.carousels_in_review > 0 || m.carousels_ready > 0 {
        format!(
            "Output tayang masih {} post, tapi {} carousel sudah siap & {} menunggu ACC — gas percepat approval biar feed tetap konsisten.",
            m.posts_published, m.carousels_ready, m.carousels_in_review
        )
    } else {
        "Data minggu ini belum lengkap atau konten masih tipis — hubungkan Instagram Unified Login atau input metrik manual lalu jadwalkan minimal 3 carousel.".to_string()
    };

    let mut analysis_points = vec![MarketingAnalysisPoint {
        area: "Konsistensi Publikasi".to_string(),
        finding: format!(
            "{} konten tayang dan {} draft baru dibuat. Saat ini ada {} carousel siap tayang dan {} gagal publish.",
            m.posts_published, m.posts_created, m.carousels_ready, m.carousels_failed
        ),
        impact: if m.carousels_failed > 0 || m.posts_published == 0 {
            "warning".to_string()
        } else if m.posts_published >= 3 {
            "positive".to_string()
        } else {
            "neutral".to_string()
        },
        metric_highlight: Some(format!("{} Published", m.posts_published)),
    }];

    analysis_points.push(MarketingAnalysisPoint {
        area: "Performa Interaksi".to_string(),
        finding: if interactions > 0 {
            format!(
                "Tercatat {} likes, {} komentar, {} saves, dan {} shares (ER {:.2}%). Pertumbuhan followers: {}.",
                m.likes,
                m.comments,
                m.saves,
                m.shares,
                m.engagement_rate_pct,
                m.followers_delta
                    .map(|d| if d >= 0 { format!("+{d}") } else { d.to_string() })
                    .unwrap_or_else(|| "belum terdata".to_string())
            )
        } else {
            "Belum ada data interaksi live. Aktifkan izin instagram_manage_insights di Unified Login atau masukkan angka insight mingguan secara manual.".to_string()
        },
        impact: if m.engagement_rate_pct >= 3.0 {
            "positive".to_string()
        } else if interactions == 0 {
            "warning".to_string()
        } else {
            "neutral".to_string()
        },
        metric_highlight: Some(format!("ER {:.2}%", m.engagement_rate_pct)),
    });

    analysis_points.push(MarketingAnalysisPoint {
        area: "Konversi & Flywheel".to_string(),
        finding: format!(
            "Masuk {} order baru ({} selesai ACC) dengan {} DM inquiry tercatat dan {} kartu ide riset baru.",
            m.orders_incoming, m.orders_completed, m.dm_inquiries, m.research_ideas_created
        ),
        impact: if m.orders_incoming > 0 {
            "positive".to_string()
        } else {
            "neutral".to_string()
        },
        metric_highlight: Some(format!("{} Order", m.orders_incoming)),
    });

    let mut action_items = vec![
        "Fokuskan 2 carousel Before–After formatting (margin 4-4-3-3 & Daftar Isi otomatis) untuk mendorong save dan share.".to_string(),
        "Cek tab Designer & Pusat Persetujuan agar antrean in_review segera diproses ke Ready Queue.".to_string(),
    ];
    if m.carousels_failed > 0 {
        action_items.push(format!(
            "Investigasi {} carousel berstatus failed di workbench sebelum jadwal tayang berikutnya.",
            m.carousels_failed
        ));
    }
    if m.reach.is_none() {
        action_items.push(
            "Konfigurasikan LLM_BASE_URL/LLM_API_KEY serta hubungkan akun Instagram Unified Login agar ringkasan mingguan otomatis makin tajam.".to_string(),
        );
    }

    let mut top_content = Vec::new();
    if let Some(ref top_title) = m.top_post_title {
        top_content.push(MarketingContentHighlight {
            title: top_title.clone(),
            format: "Carousel / Feed".to_string(),
            metric_label: if interactions > 0 {
                format!("{interactions} interaksi")
            } else {
                "Terbaru Tayang".to_string()
            },
            insight: "Konten dengan sinyal performa terbaik atau tayang paling mutakhir pada periode ini.".to_string(),
            permalink: m.top_post_permalink.clone(),
        });
    } else if let Some(top_cat) = m.category_breakdown.first() {
        top_content.push(MarketingContentHighlight {
            title: format!("Pilar Konten Dominan: {}", top_cat.category),
            format: "Kategori".to_string(),
            metric_label: format!("{} carousel", top_cat.count),
            insight: "Menjadi fokus utama produksi konten pada pipeline saat ini.".to_string(),
            permalink: None,
        });
    }

    GeneratedMarketingAnalysis {
        title,
        executive_summary,
        short_note,
        analysis_points,
        action_items,
        top_content,
        llm_used: false,
        llm_model: None,
    }
}

pub async fn generate_and_store_weekly_report(
    state: &AppState,
    req: GenerateMarketingReportRequest,
    actor_label: &str,
) -> Result<MarketingWeeklyReportDto, AppError> {
    let (period_start, period_end) =
        parse_period_bounds(req.period_start.as_deref(), req.period_end.as_deref())?;
    let channel = normalize_channel(req.channel.as_deref());
    let week_label = iso_week_label(period_end);

    let (metrics, data_source) = collect_weekly_metrics(
        state,
        period_start,
        period_end,
        &channel,
        req.manual_metrics.as_ref(),
    )
    .await?;

    let extra_notes = req
        .manual_metrics
        .as_ref()
        .and_then(|m| m.extra_notes.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let custom_focus = req
        .custom_focus
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let analysis = generate_marketing_analysis(
        &state.config,
        &metrics,
        &week_label,
        period_start,
        period_end,
        &channel,
        custom_focus.as_deref(),
        extra_notes,
    )
    .await;

    let report_id = Uuid::now_v7().to_string();
    let now = Utc::now().to_rfc3339();
    let metrics_json = serde_json::to_string(&metrics).unwrap_or_else(|_| "{}".to_string());
    let points_json =
        serde_json::to_string(&analysis.analysis_points).unwrap_or_else(|_| "[]".to_string());
    let actions_json =
        serde_json::to_string(&analysis.action_items).unwrap_or_else(|_| "[]".to_string());
    let top_json =
        serde_json::to_string(&analysis.top_content).unwrap_or_else(|_| "[]".to_string());

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO marketing_weekly_reports ( \
         id, week_label, period_start, period_end, channel, title, executive_summary, short_note, \
         metrics_json, analysis_points_json, action_items_json, top_content_json, data_source, \
         llm_used, llm_model, custom_focus, status, created_by, created_at, updated_at \
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'submitted', ?, ?, ?)",
    )
    .bind(&report_id)
    .bind(&week_label)
    .bind(period_start.to_rfc3339())
    .bind(period_end.to_rfc3339())
    .bind(&channel)
    .bind(&analysis.title)
    .bind(&analysis.executive_summary)
    .bind(&analysis.short_note)
    .bind(&metrics_json)
    .bind(&points_json)
    .bind(&actions_json)
    .bind(&top_json)
    .bind(&data_source)
    .bind(if analysis.llm_used { 1i64 } else { 0i64 })
    .bind(&analysis.llm_model)
    .bind(&custom_focus)
    .bind(actor_label)
    .bind(&now)
    .bind(&now)
    .execute(&mut *tx)
    .await?;

    let notify_inbox = req.notify_inbox.unwrap_or(true);
    let perm_title = format!("Laporan Mingguan Marketing ({week_label})");
    let perm_payload = json!({
        "week_label": week_label,
        "channel": channel,
        "llm_used": analysis.llm_used,
        "posts_published": metrics.posts_published,
        "orders_incoming": metrics.orders_incoming,
        "engagement_rate_pct": metrics.engagement_rate_pct
    });

    if notify_inbox {
        upsert_pending_permission(
            &mut tx,
            PermissionGateType::MarketingWeeklyReport,
            "marketing_report",
            &report_id,
            &perm_title,
            &analysis.short_note,
            perm_payload.clone(),
            actor_label,
        )
        .await?;
    }

    tx.commit().await?;

    if notify_inbox {
        crate::telegram::spawn_notify_permission(
            state.clone(),
            PermissionGateType::MarketingWeeklyReport,
            "marketing_report".to_string(),
            report_id.clone(),
            perm_title,
            analysis.short_note.clone(),
            perm_payload,
            actor_label.to_string(),
        );
    }

    let row: MarketingReportRow = sqlx::query_as(
        "SELECT id, week_label, period_start, period_end, channel, title, executive_summary, short_note, \
         metrics_json, analysis_points_json, action_items_json, top_content_json, data_source, \
         llm_used, llm_model, custom_focus, status, executive_note, acknowledged_by, acknowledged_at, \
         created_by, created_at, updated_at FROM marketing_weekly_reports WHERE id = ?",
    )
    .bind(&report_id)
    .fetch_one(&state.pool)
    .await?;

    Ok(row_to_dto(row))
}

pub fn spawn_weekly_marketing_scheduler(state: AppState) {
    if !state.config.marketing_schedule.enabled {
        tracing::info!("Marketing weekly auto-report scheduler disabled");
        return;
    }

    let target_weekday = weekday_from_str(&state.config.marketing_schedule.weekday);
    let target_hour_utc = state.config.marketing_schedule.hour_utc;
    tracing::info!(
        weekday = ?target_weekday,
        hour_utc = target_hour_utc,
        "Started Divisi Marketing weekly auto-report scheduler"
    );

    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(StdDuration::from_secs(1800));
        loop {
            ticker.tick().await;
            let now = Utc::now();
            if now.weekday() != target_weekday || now.hour() < target_hour_utc {
                continue;
            }
            let week = iso_week_label(now);
            let exists: Result<(i64,), sqlx::Error> = sqlx::query_as(
                "SELECT COUNT(*) FROM marketing_weekly_reports WHERE week_label = ?",
            )
            .bind(&week)
            .fetch_one(&state.pool)
            .await;

            if matches!(exists, Ok((0,))) {
                tracing::info!(week = %week, "Generating scheduled weekly Marketing report");
                if let Err(err) = generate_and_store_weekly_report(
                    &state,
                    GenerateMarketingReportRequest {
                        channel: Some("all".to_string()),
                        notify_inbox: Some(true),
                        ..Default::default()
                    },
                    "agent:marketing-weekly",
                )
                .await
                {
                    tracing::warn!(error = %err, week = %week, "Scheduled weekly Marketing report failed");
                }
            }
        }
    });
}

pub fn sanitize_forbidden_word(raw: &str) -> String {
    let mut result = raw.to_string();
    for bad in ["joki", "Joki", "JOKI"] {
        if result.contains(bad) {
            result = result.replace(bad, "jasa perapihan");
        }
    }
    result
}

fn format_idr_plain(amount: i64) -> String {
    let s = amount.abs().to_string();
    let mut out = String::new();
    for (idx, ch) in s.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    let formatted: String = out.chars().rev().collect();
    if amount < 0 {
        format!("-{formatted}")
    } else {
        formatted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_replaces_forbidden_word() {
        assert_eq!(
            sanitize_forbidden_word("Hindari istilah joki dan Joki."),
            "Hindari istilah jasa perapihan dan jasa perapihan."
        );
    }

    #[test]
    fn iso_week_label_formats_correctly() {
        let dt = DateTime::parse_from_rfc3339("2026-12-26T01:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let label = iso_week_label(dt);
        assert!(label.starts_with("2026-W"));
    }

    #[test]
    fn format_idr_inserts_thousand_separators() {
        assert_eq!(format_idr_plain(0), "0");
        assert_eq!(format_idr_plain(150000), "150.000");
        assert_eq!(format_idr_plain(1250000), "1.250.000");
    }
}
