use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use sqlx::{QueryBuilder, Sqlite};

use crate::{
    auth::Principal,
    error::AppError,
    marketing::{
        active_instagram_summary, build_schedule_status, collect_weekly_metrics,
        generate_and_store_weekly_report, normalize_channel, parse_period_bounds, row_to_dto,
        MarketingReportRow,
    },
    models::{
        ApiScope, GenerateMarketingReportRequest, ListMarketingReportsQuery,
        MarketingOverviewResponse, MarketingReportListResponse, MarketingReportStatus,
        MarketingWeeklyReportDto, PermissionGateType, PermissionStatus,
        UpdateMarketingReportRequest,
    },
    routes::permissions::auto_resolve_pending_permissions,
    AppState,
};

#[utoipa::path(
    get,
    path = "/api/v1/marketing/overview",
    tag = "Marketing",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Divisi Marketing live 7-day overview, LLM status, schedule, and latest report", body = MarketingOverviewResponse)
    )
)]
pub async fn get_marketing_overview(
    State(state): State<AppState>,
    principal: Principal,
) -> Result<Json<MarketingOverviewResponse>, AppError> {
    principal.require_scope(ApiScope::MarketingRead)?;

    let (period_start, period_end) = parse_period_bounds(None, None)?;
    let (live_metrics, _) =
        collect_weekly_metrics(&state, period_start, period_end, "all", None).await?;
    let schedule = build_schedule_status(&state).await?;
    let (instagram_connected, instagram_username) = active_instagram_summary(&state).await;

    let (total_reports,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM marketing_weekly_reports")
        .fetch_one(&state.pool)
        .await?;
    let (unacknowledged_count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM marketing_weekly_reports WHERE status = 'submitted'")
            .fetch_one(&state.pool)
            .await?;

    let latest_row: Option<MarketingReportRow> = sqlx::query_as(
        "SELECT id, week_label, period_start, period_end, channel, title, executive_summary, short_note, \
         metrics_json, analysis_points_json, action_items_json, top_content_json, data_source, \
         llm_used, llm_model, custom_focus, status, executive_note, acknowledged_by, acknowledged_at, \
         created_by, created_at, updated_at \
         FROM marketing_weekly_reports ORDER BY period_end DESC, created_at DESC LIMIT 1",
    )
    .fetch_optional(&state.pool)
    .await?;

    Ok(Json(MarketingOverviewResponse {
        llm_configured: state.config.llm_base_url.is_some() && state.config.llm_api_key.is_some(),
        llm_model: state.config.llm_model.clone(),
        instagram_connected,
        instagram_username,
        live_period_start: period_start.to_rfc3339(),
        live_period_end: period_end.to_rfc3339(),
        live_metrics,
        schedule,
        total_reports,
        unacknowledged_count,
        latest_report: latest_row.map(row_to_dto),
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/marketing/reports",
    tag = "Marketing",
    security(("bearer_auth" = [])),
    params(ListMarketingReportsQuery),
    responses(
        (status = 200, description = "Archive of weekly marketing reports", body = MarketingReportListResponse)
    )
)]
pub async fn list_marketing_reports(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<ListMarketingReportsQuery>,
) -> Result<Json<MarketingReportListResponse>, AppError> {
    principal.require_scope(ApiScope::MarketingRead)?;

    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let channel_filter = query
        .channel
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty() && s != "all");
    let status_filter = query
        .status
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty() && s != "all");

    let mut count_qb: QueryBuilder<Sqlite> =
        QueryBuilder::new("SELECT COUNT(*) FROM marketing_weekly_reports WHERE 1=1");
    if let Some(ref ch) = channel_filter {
        count_qb
            .push(" AND channel = ")
            .push_bind(normalize_channel(Some(ch)));
    }
    if let Some(ref st) = status_filter {
        count_qb.push(" AND status = ").push_bind(st.clone());
    }
    let (total,): (i64,) = count_qb.build_query_as().fetch_one(&state.pool).await?;

    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
        "SELECT id, week_label, period_start, period_end, channel, title, executive_summary, short_note, \
         metrics_json, analysis_points_json, action_items_json, top_content_json, data_source, \
         llm_used, llm_model, custom_focus, status, executive_note, acknowledged_by, acknowledged_at, \
         created_by, created_at, updated_at FROM marketing_weekly_reports WHERE 1=1",
    );
    if let Some(ref ch) = channel_filter {
        qb.push(" AND channel = ")
            .push_bind(normalize_channel(Some(ch)));
    }
    if let Some(ref st) = status_filter {
        qb.push(" AND status = ").push_bind(st.clone());
    }
    qb.push(" ORDER BY period_end DESC, created_at DESC LIMIT ")
        .push_bind(limit);

    let rows: Vec<MarketingReportRow> = qb.build_query_as().fetch_all(&state.pool).await?;
    let items = rows.into_iter().map(row_to_dto).collect();
    Ok(Json(MarketingReportListResponse { items, total }))
}

#[utoipa::path(
    get,
    path = "/api/v1/marketing/reports/{id}",
    tag = "Marketing",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Marketing weekly report ID")),
    responses(
        (status = 200, description = "Marketing weekly report detail", body = MarketingWeeklyReportDto),
        (status = 404, description = "Report not found")
    )
)]
pub async fn get_marketing_report(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<MarketingWeeklyReportDto>, AppError> {
    principal.require_scope(ApiScope::MarketingRead)?;

    let row: MarketingReportRow = sqlx::query_as(
        "SELECT id, week_label, period_start, period_end, channel, title, executive_summary, short_note, \
         metrics_json, analysis_points_json, action_items_json, top_content_json, data_source, \
         llm_used, llm_model, custom_focus, status, executive_note, acknowledged_by, acknowledged_at, \
         created_by, created_at, updated_at FROM marketing_weekly_reports WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Laporan marketing tidak ditemukan".to_string()))?;

    Ok(Json(row_to_dto(row)))
}

#[utoipa::path(
    post,
    path = "/api/v1/marketing/reports/generate",
    tag = "Marketing",
    security(("bearer_auth" = [])),
    request_body = Option<GenerateMarketingReportRequest>,
    responses(
        (status = 201, description = "Weekly marketing report generated via LLM API (or deterministic fallback)", body = MarketingWeeklyReportDto)
    )
)]
pub async fn generate_marketing_report(
    State(state): State<AppState>,
    principal: Principal,
    body: Option<Json<GenerateMarketingReportRequest>>,
) -> Result<(StatusCode, Json<MarketingWeeklyReportDto>), AppError> {
    principal.require_scope(ApiScope::MarketingWrite)?;

    let actor_label = match principal {
        Principal::Admin { .. } => "agent:marketing-weekly".to_string(),
        Principal::ApiKey { name, .. } => format!("key:{name}"),
    };
    let req = body.map(|Json(b)| b).unwrap_or_default();
    let report = generate_and_store_weekly_report(&state, req, &actor_label).await?;
    Ok((StatusCode::CREATED, Json(report)))
}

#[utoipa::path(
    patch,
    path = "/api/v1/marketing/reports/{id}",
    tag = "Marketing",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Marketing weekly report ID")),
    request_body = UpdateMarketingReportRequest,
    responses(
        (status = 200, description = "Weekly marketing report updated", body = MarketingWeeklyReportDto),
        (status = 403, description = "Admin only"),
        (status = 404, description = "Report not found")
    )
)]
pub async fn update_marketing_report(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    Json(payload): Json<UpdateMarketingReportRequest>,
) -> Result<Json<MarketingWeeklyReportDto>, AppError> {
    principal.require_admin()?;
    let (_, _, actor_label) = principal.actor_tuple();

    let existing: MarketingReportRow = sqlx::query_as(
        "SELECT id, week_label, period_start, period_end, channel, title, executive_summary, short_note, \
         metrics_json, analysis_points_json, action_items_json, top_content_json, data_source, \
         llm_used, llm_model, custom_focus, status, executive_note, acknowledged_by, acknowledged_at, \
         created_by, created_at, updated_at FROM marketing_weekly_reports WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Laporan marketing tidak ditemukan".to_string()))?;

    let now = Utc::now().to_rfc3339();
    let next_status = payload
        .status
        .unwrap_or_else(|| MarketingReportStatus::from_db(&existing.status));
    let next_short_note = payload
        .short_note
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(existing.short_note);
    let next_exec_note = match payload.executive_note {
        Some(opt) => opt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        None => existing.executive_note,
    };

    let (ack_by, ack_at) = if next_status == MarketingReportStatus::Acknowledged {
        (Some(actor_label.clone()), Some(now.clone()))
    } else if next_status == MarketingReportStatus::RevisionRequested {
        (None, None)
    } else {
        (existing.acknowledged_by, existing.acknowledged_at)
    };

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE marketing_weekly_reports SET status = ?, short_note = ?, executive_note = ?, \
         acknowledged_by = ?, acknowledged_at = ?, updated_at = ? WHERE id = ?",
    )
    .bind(next_status.as_str())
    .bind(&next_short_note)
    .bind(&next_exec_note)
    .bind(&ack_by)
    .bind(&ack_at)
    .bind(&now)
    .bind(&id)
    .execute(&mut *tx)
    .await?;

    match next_status {
        MarketingReportStatus::Acknowledged => {
            auto_resolve_pending_permissions(
                &mut *tx,
                "marketing_report",
                &id,
                PermissionGateType::MarketingWeeklyReport,
                PermissionStatus::Approved,
                &actor_label,
                next_exec_note.as_deref(),
            )
            .await?;
        }
        MarketingReportStatus::RevisionRequested => {
            auto_resolve_pending_permissions(
                &mut *tx,
                "marketing_report",
                &id,
                PermissionGateType::MarketingWeeklyReport,
                PermissionStatus::Rejected,
                &actor_label,
                next_exec_note.as_deref(),
            )
            .await?;
        }
        MarketingReportStatus::Submitted => {}
    }

    tx.commit().await?;

    let updated: MarketingReportRow = sqlx::query_as(
        "SELECT id, week_label, period_start, period_end, channel, title, executive_summary, short_note, \
         metrics_json, analysis_points_json, action_items_json, top_content_json, data_source, \
         llm_used, llm_model, custom_focus, status, executive_note, acknowledged_by, acknowledged_at, \
         created_by, created_at, updated_at FROM marketing_weekly_reports WHERE id = ?",
    )
    .bind(&id)
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(row_to_dto(updated)))
}

#[utoipa::path(
    delete,
    path = "/api/v1/marketing/reports/{id}",
    tag = "Marketing",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Marketing weekly report ID")),
    responses(
        (status = 204, description = "Report deleted"),
        (status = 403, description = "Admin only"),
        (status = 404, description = "Report not found")
    )
)]
pub async fn delete_marketing_report(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    principal.require_admin()?;

    let mut tx = state.pool.begin().await?;
    let res = sqlx::query("DELETE FROM marketing_weekly_reports WHERE id = ?")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound(
            "Laporan marketing tidak ditemukan".to_string(),
        ));
    }
    sqlx::query(
        "DELETE FROM permission_requests WHERE entity_type = 'marketing_report' AND entity_id = ?",
    )
    .bind(&id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}
