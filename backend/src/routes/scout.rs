use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use chrono::{Duration, Utc};
use serde_json::json;
use sqlx::{QueryBuilder, Sqlite, SqlitePool};
use uuid::Uuid;

use crate::{
    auth::Principal,
    db::record_order_activity,
    error::AppError,
    models::{
        ApiScope, ApplyScoutToOrderResponse, ClaimScoutRequest, CompanyProfileDto,
        CompanyScrapeRequestDto, CreateScoutRequestPayload, FailScoutRequest,
        ListScoutRequestsQuery, OrderScoutRequestPayload, ScoutRequestListResponse,
        ScoutRequestStatus, ScoutSourceDto, ScoutStatsResponse, SubmitScoutResultRequest,
    },
    routes::orders::apply_company_intel_to_order,
    scout::{
        auto_summary_from_profile, execute_builtin_company_scrape,
        format_company_profile_for_notes, infer_company_name_from_text, normalize_company_url,
    },
    AppState,
};

const MAX_COMPANY_NAME_CHARS: usize = 160;
const MAX_NOTES_CHARS: usize = 1000;
const DEFAULT_SCOUT_LEASE_SECS: i64 = 600;

#[derive(sqlx::FromRow)]
struct ScoutRequestRow {
    id: String,
    order_id: Option<String>,
    order_code: Option<String>,
    company_name: String,
    company_url: Option<String>,
    location_hint: Option<String>,
    focus_fields_json: String,
    request_notes: String,
    status: String,
    priority: String,
    requested_by_type: String,
    requested_by_id: String,
    requested_by_label: String,
    locked_by: Option<String>,
    locked_until: Option<String>,
    result_profile_json: Option<String>,
    result_summary: Option<String>,
    sources_json: String,
    raw_excerpt: Option<String>,
    scrape_method: Option<String>,
    llm_used: i64,
    last_error: Option<String>,
    applied_to_order_at: Option<String>,
    applied_by: Option<String>,
    created_at: String,
    updated_at: String,
    completed_at: Option<String>,
}

const SELECT_SCOUT_COLUMNS: &str = "id, order_id, order_code, company_name, company_url, \
    location_hint, focus_fields_json, request_notes, status, priority, \
    requested_by_type, requested_by_id, requested_by_label, locked_by, locked_until, \
    result_profile_json, result_summary, sources_json, raw_excerpt, scrape_method, \
    llm_used, last_error, applied_to_order_at, applied_by, created_at, updated_at, completed_at";

fn row_to_dto(row: ScoutRequestRow) -> CompanyScrapeRequestDto {
    let focus_fields: Vec<String> =
        serde_json::from_str(&row.focus_fields_json).unwrap_or_default();
    let result_profile: Option<CompanyProfileDto> = row
        .result_profile_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());
    let sources: Vec<ScoutSourceDto> = serde_json::from_str(&row.sources_json).unwrap_or_default();

    CompanyScrapeRequestDto {
        id: row.id,
        order_id: row.order_id,
        order_code: row.order_code,
        company_name: row.company_name,
        company_url: row.company_url,
        location_hint: row.location_hint,
        focus_fields,
        request_notes: row.request_notes,
        status: ScoutRequestStatus::from_db(&row.status),
        priority: row.priority,
        requested_by_type: row.requested_by_type,
        requested_by_id: row.requested_by_id,
        requested_by_label: row.requested_by_label,
        locked_by: row.locked_by,
        locked_until: row.locked_until,
        result_profile,
        result_summary: row.result_summary,
        sources,
        raw_excerpt: row.raw_excerpt,
        scrape_method: row.scrape_method,
        llm_used: row.llm_used != 0,
        last_error: row.last_error,
        applied_to_order_at: row.applied_to_order_at,
        applied_by: row.applied_by,
        created_at: row.created_at,
        updated_at: row.updated_at,
        completed_at: row.completed_at,
    }
}

async fn fetch_scout_row(pool: &SqlitePool, id: &str) -> Result<ScoutRequestRow, AppError> {
    let sql = format!("SELECT {SELECT_SCOUT_COLUMNS} FROM company_scrape_requests WHERE id = ?");
    sqlx::query_as(&sql)
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| AppError::NotFound("Request Divisi Scout tidak ditemukan".to_string()))
}

pub(crate) async fn fetch_order_scout_requests_internal(
    pool: &SqlitePool,
    order_id: &str,
) -> Result<Vec<CompanyScrapeRequestDto>, AppError> {
    let sql = format!(
        "SELECT {SELECT_SCOUT_COLUMNS} FROM company_scrape_requests \
         WHERE order_id = ? ORDER BY created_at DESC LIMIT 50"
    );
    let rows: Vec<ScoutRequestRow> = sqlx::query_as(&sql).bind(order_id).fetch_all(pool).await?;
    Ok(rows.into_iter().map(row_to_dto).collect())
}

fn normalize_priority(raw: Option<&str>) -> String {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("urgent") | Some("high") => "urgent".to_string(),
        _ => "normal".to_string(),
    }
}

fn sanitize_focus_fields(fields: &[String]) -> Vec<String> {
    fields
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .take(12)
        .collect()
}

fn validate_source_urls(sources: &[ScoutSourceDto]) -> Result<(), AppError> {
    for src in sources {
        let u = src.url.trim();
        if !u.is_empty() && !u.starts_with("http://") && !u.starts_with("https://") {
            return Err(AppError::BadRequest(format!(
                "URL sumber '{}' tidak valid (wajib http:// atau https://).",
                u
            )));
        }
    }
    Ok(())
}

async fn run_builtin_and_persist(
    state: &AppState,
    req_id: &str,
) -> Result<CompanyScrapeRequestDto, AppError> {
    let row = fetch_scout_row(&state.pool, req_id).await?;
    if let Some(ref raw_url) = row.company_url {
        let _ = normalize_company_url(raw_url)?;
    }
    let focus_fields: Vec<String> =
        serde_json::from_str(&row.focus_fields_json).unwrap_or_default();
    let now_start = Utc::now().to_rfc3339();
    let lock_until = (Utc::now() + Duration::seconds(120)).to_rfc3339();

    sqlx::query(
        "UPDATE company_scrape_requests \
         SET status = 'in_progress', locked_by = 'builtin:scout-server', locked_until = ?, \
             last_error = NULL, updated_at = ? WHERE id = ?",
    )
    .bind(&lock_until)
    .bind(&now_start)
    .bind(req_id)
    .execute(&state.pool)
    .await?;

    let scrape_res = execute_builtin_company_scrape(
        &state.config,
        &row.company_name,
        row.company_url.as_deref(),
        row.location_hint.as_deref(),
        &focus_fields,
    )
    .await;

    let now_end = Utc::now().to_rfc3339();
    match scrape_res {
        Ok(outcome) => {
            let profile_json =
                serde_json::to_string(&outcome.profile).unwrap_or_else(|_| "{}".to_string());
            let sources_json =
                serde_json::to_string(&outcome.sources).unwrap_or_else(|_| "[]".to_string());
            sqlx::query(
                "UPDATE company_scrape_requests \
                 SET status = 'completed', locked_by = NULL, locked_until = NULL, \
                     result_profile_json = ?, result_summary = ?, sources_json = ?, \
                     raw_excerpt = ?, scrape_method = ?, llm_used = ?, last_error = NULL, \
                     completed_at = ?, updated_at = ? \
                 WHERE id = ?",
            )
            .bind(&profile_json)
            .bind(&outcome.summary)
            .bind(&sources_json)
            .bind(&outcome.raw_excerpt)
            .bind(&outcome.scrape_method)
            .bind(if outcome.llm_used { 1i64 } else { 0i64 })
            .bind(&now_end)
            .bind(&now_end)
            .bind(req_id)
            .execute(&state.pool)
            .await?;
        }
        Err(err) => {
            let msg = match err {
                AppError::BadRequest(m) => m,
                AppError::BadGateway(m) => m,
                other => other.to_string(),
            };
            sqlx::query(
                "UPDATE company_scrape_requests \
                 SET status = 'failed', locked_by = NULL, locked_until = NULL, \
                     last_error = ?, updated_at = ? \
                 WHERE id = ?",
            )
            .bind(&msg)
            .bind(&now_end)
            .bind(req_id)
            .execute(&state.pool)
            .await?;
        }
    }

    Ok(row_to_dto(fetch_scout_row(&state.pool, req_id).await?))
}

#[allow(clippy::too_many_arguments)]
async fn create_scout_request_internal(
    state: &AppState,
    principal: &Principal,
    order_id: Option<String>,
    raw_company_name: String,
    raw_company_url: Option<String>,
    location_hint: Option<String>,
    focus_fields: Vec<String>,
    request_notes: Option<String>,
    priority: Option<String>,
    run_immediately: bool,
) -> Result<CompanyScrapeRequestDto, AppError> {
    let company_name = raw_company_name.trim().to_string();
    if company_name.is_empty() {
        return Err(AppError::BadRequest(
            "Nama perusahaan / instansi wajib diisi.".to_string(),
        ));
    }
    if company_name.chars().count() > MAX_COMPANY_NAME_CHARS {
        return Err(AppError::BadRequest(format!(
            "Nama perusahaan maksimal {MAX_COMPANY_NAME_CHARS} karakter."
        )));
    }

    let company_url = match raw_company_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(u) => Some(normalize_company_url(u)?),
        None => None,
    };

    let clean_location = location_hint
        .map(|s| s.trim().chars().take(120).collect::<String>())
        .filter(|s| !s.is_empty());
    let clean_notes: String = request_notes
        .unwrap_or_default()
        .trim()
        .chars()
        .take(MAX_NOTES_CHARS)
        .collect();
    let clean_focus = sanitize_focus_fields(&focus_fields);
    let focus_json = serde_json::to_string(&clean_focus).unwrap_or_else(|_| "[]".to_string());
    let norm_priority = normalize_priority(priority.as_deref());

    let clean_order_id = order_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let mut resolved_order_code: Option<String> = None;
    if let Some(ref oid) = clean_order_id {
        let found: Option<(String,)> = sqlx::query_as("SELECT order_code FROM orders WHERE id = ?")
            .bind(oid)
            .fetch_optional(&state.pool)
            .await?;
        let (code,) =
            found.ok_or_else(|| AppError::NotFound("Order tidak ditemukan".to_string()))?;
        resolved_order_code = Some(code);
    }

    let (actor_type, actor_id, actor_label) = principal.actor_tuple();
    let req_id = Uuid::now_v7().to_string();
    let now = Utc::now().to_rfc3339();

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO company_scrape_requests \
         (id, order_id, order_code, company_name, company_url, location_hint, focus_fields_json, \
          request_notes, status, priority, requested_by_type, requested_by_id, requested_by_label, \
          sources_json, llm_used, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'pending', ?, ?, ?, ?, '[]', 0, ?, ?)",
    )
    .bind(&req_id)
    .bind(&clean_order_id)
    .bind(&resolved_order_code)
    .bind(&company_name)
    .bind(&company_url)
    .bind(&clean_location)
    .bind(&focus_json)
    .bind(&clean_notes)
    .bind(&norm_priority)
    .bind(actor_type)
    .bind(&actor_id)
    .bind(&actor_label)
    .bind(&now)
    .bind(&now)
    .execute(&mut *tx)
    .await?;

    if let Some(ref oid) = clean_order_id {
        record_order_activity(
            &mut *tx,
            oid,
            actor_type,
            &actor_id,
            &actor_label,
            "scout_requested",
            json!({
                "scout_request_id": req_id,
                "company_name": company_name,
                "company_url": company_url,
                "priority": norm_priority,
            }),
        )
        .await?;
    }

    tx.commit().await?;

    if run_immediately {
        run_builtin_and_persist(state, &req_id).await
    } else {
        Ok(row_to_dto(fetch_scout_row(&state.pool, &req_id).await?))
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/scout/stats",
    tag = "Scout",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Divisi Scout queue statistics", body = ScoutStatsResponse)
    )
)]
pub async fn scout_stats(
    State(state): State<AppState>,
    principal: Principal,
) -> Result<Json<ScoutStatsResponse>, AppError> {
    principal.require_any_scope(&[ApiScope::ScoutRead, ApiScope::OrdersRead])?;
    let rows: Vec<(String, i64)> =
        sqlx::query_as("SELECT status, COUNT(*) FROM company_scrape_requests GROUP BY status")
            .fetch_all(&state.pool)
            .await?;

    let mut pending = 0;
    let mut in_progress = 0;
    let mut completed = 0;
    let mut failed = 0;
    for (st, cnt) in rows {
        match st.as_str() {
            "pending" => pending = cnt,
            "in_progress" => in_progress = cnt,
            "completed" => completed = cnt,
            "failed" => failed = cnt,
            _ => {}
        }
    }
    let (applied_count,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM company_scrape_requests WHERE applied_to_order_at IS NOT NULL",
    )
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(ScoutStatsResponse {
        total: pending + in_progress + completed + failed,
        pending,
        in_progress,
        completed,
        failed,
        applied_count,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/scout/requests",
    tag = "Scout",
    security(("bearer_auth" = [])),
    params(ListScoutRequestsQuery),
    responses(
        (status = 200, description = "List company scrape requests", body = ScoutRequestListResponse)
    )
)]
pub async fn list_scout_requests(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<ListScoutRequestsQuery>,
) -> Result<Json<ScoutRequestListResponse>, AppError> {
    principal.require_any_scope(&[ApiScope::ScoutRead, ApiScope::OrdersRead])?;

    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let offset = query.offset.unwrap_or(0).max(0);
    let status_filter = query
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
        .map(|s| s.to_ascii_lowercase());
    let order_filter = query
        .order_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let q_pat = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s.to_lowercase()));

    let mut count_qb: QueryBuilder<Sqlite> =
        QueryBuilder::new("SELECT COUNT(*) FROM company_scrape_requests WHERE 1=1");
    if let Some(ref st) = status_filter {
        count_qb.push(" AND status = ").push_bind(st.clone());
    }
    if let Some(oid) = order_filter {
        count_qb.push(" AND order_id = ").push_bind(oid.to_string());
    }
    if let Some(ref pat) = q_pat {
        count_qb
            .push(" AND (LOWER(company_name) LIKE ")
            .push_bind(pat.clone())
            .push(" OR LOWER(COALESCE(order_code, '')) LIKE ")
            .push_bind(pat.clone())
            .push(" OR LOWER(COALESCE(location_hint, '')) LIKE ")
            .push_bind(pat.clone())
            .push(")");
    }
    let (total,): (i64,) = count_qb.build_query_as().fetch_one(&state.pool).await?;

    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(format!(
        "SELECT {SELECT_SCOUT_COLUMNS} FROM company_scrape_requests WHERE 1=1"
    ));
    if let Some(ref st) = status_filter {
        qb.push(" AND status = ").push_bind(st.clone());
    }
    if let Some(oid) = order_filter {
        qb.push(" AND order_id = ").push_bind(oid.to_string());
    }
    if let Some(ref pat) = q_pat {
        qb.push(" AND (LOWER(company_name) LIKE ")
            .push_bind(pat.clone())
            .push(" OR LOWER(COALESCE(order_code, '')) LIKE ")
            .push_bind(pat.clone())
            .push(" OR LOWER(COALESCE(location_hint, '')) LIKE ")
            .push_bind(pat.clone())
            .push(")");
    }
    qb.push(
        " ORDER BY CASE WHEN status = 'pending' AND priority = 'urgent' THEN 0 \
                    WHEN status = 'pending' THEN 1 \
                    WHEN status = 'in_progress' THEN 2 \
                    WHEN status = 'failed' THEN 3 \
                    ELSE 4 END ASC, created_at DESC LIMIT ",
    )
    .push_bind(limit)
    .push(" OFFSET ")
    .push_bind(offset);

    let rows: Vec<ScoutRequestRow> = qb.build_query_as().fetch_all(&state.pool).await?;
    let items = rows.into_iter().map(row_to_dto).collect();

    Ok(Json(ScoutRequestListResponse {
        items,
        total,
        limit,
        offset,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/scout/requests/{id}",
    tag = "Scout",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Scout request ID")),
    responses(
        (status = 200, description = "Company scrape request detail", body = CompanyScrapeRequestDto),
        (status = 404, description = "Not found")
    )
)]
pub async fn get_scout_request(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<CompanyScrapeRequestDto>, AppError> {
    principal.require_any_scope(&[ApiScope::ScoutRead, ApiScope::OrdersRead])?;
    Ok(Json(row_to_dto(fetch_scout_row(&state.pool, &id).await?)))
}

#[utoipa::path(
    post,
    path = "/api/v1/scout/requests",
    tag = "Scout",
    security(("bearer_auth" = [])),
    request_body = CreateScoutRequestPayload,
    responses(
        (status = 201, description = "Company scrape request created", body = CompanyScrapeRequestDto),
        (status = 400, description = "Invalid payload or blocked SSRF URL")
    )
)]
pub async fn create_scout_request(
    State(state): State<AppState>,
    principal: Principal,
    Json(payload): Json<CreateScoutRequestPayload>,
) -> Result<(StatusCode, Json<CompanyScrapeRequestDto>), AppError> {
    principal.require_any_scope(&[ApiScope::ScoutWrite, ApiScope::OrdersWrite])?;
    let created = create_scout_request_internal(
        &state,
        &principal,
        payload.order_id,
        payload.company_name,
        payload.company_url,
        payload.location_hint,
        payload.focus_fields,
        payload.request_notes,
        payload.priority,
        payload.run_immediately.unwrap_or(false),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(created)))
}

#[utoipa::path(
    post,
    path = "/api/v1/orders/{id}/scout-company",
    tag = "Scout",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Order ID")),
    request_body = OrderScoutRequestPayload,
    responses(
        (status = 201, description = "Company scrape request created for order", body = CompanyScrapeRequestDto),
        (status = 400, description = "Company name missing or invalid URL"),
        (status = 404, description = "Order not found")
    )
)]
pub async fn request_order_company_scout(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    Json(payload): Json<OrderScoutRequestPayload>,
) -> Result<(StatusCode, Json<CompanyScrapeRequestDto>), AppError> {
    principal.require_any_scope(&[ApiScope::OrdersWrite, ApiScope::ScoutWrite])?;
    let order_notes: Option<(String, String, String)> = sqlx::query_as(
        "SELECT raw_notes, raw_docx_extracted_text, institution_name FROM orders WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?;
    let (raw_notes, raw_docx_text, institution_name) =
        order_notes.ok_or_else(|| AppError::NotFound("Order tidak ditemukan".to_string()))?;

    let fallback_institution = Some(institution_name.trim().to_string()).filter(|s| !s.is_empty());
    let company_name = payload
        .company_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| infer_company_name_from_text(&format!("{raw_notes}\n{raw_docx_text}")))
        .or(fallback_institution)
        .ok_or_else(|| {
            AppError::BadRequest(
                "Nama perusahaan tidak terdeteksi di catatan order — isi field 'company_name'."
                    .to_string(),
            )
        })?;

    let created = create_scout_request_internal(
        &state,
        &principal,
        Some(id),
        company_name,
        payload.company_url,
        payload.location_hint,
        payload.focus_fields,
        payload.request_notes,
        payload.priority,
        payload.run_immediately.unwrap_or(false),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(created)))
}

#[utoipa::path(
    get,
    path = "/api/v1/orders/{id}/scout-requests",
    tag = "Scout",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Order ID")),
    responses(
        (status = 200, description = "Scout requests linked to order", body = ScoutRequestListResponse),
        (status = 404, description = "Order not found")
    )
)]
pub async fn list_order_scout_requests(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<ScoutRequestListResponse>, AppError> {
    principal.require_any_scope(&[ApiScope::OrdersRead, ApiScope::ScoutRead])?;
    let exists: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM orders WHERE id = ?")
        .bind(&id)
        .fetch_optional(&state.pool)
        .await?;
    if exists.is_none() {
        return Err(AppError::NotFound("Order tidak ditemukan".to_string()));
    }
    let items = fetch_order_scout_requests_internal(&state.pool, &id).await?;
    let total = items.len() as i64;
    Ok(Json(ScoutRequestListResponse {
        items,
        total,
        limit: 50,
        offset: 0,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/scout/requests/claim-next",
    tag = "Scout",
    security(("bearer_auth" = [])),
    request_body(content = Option<ClaimScoutRequest>, description = "Optional lease duration in seconds"),
    responses(
        (status = 200, description = "Claimed next pending scrape request", body = CompanyScrapeRequestDto),
        (status = 204, description = "Queue is empty")
    )
)]
pub async fn claim_next_scout_request(
    State(state): State<AppState>,
    principal: Principal,
    body: Option<Json<ClaimScoutRequest>>,
) -> Result<Response, AppError> {
    principal.require_scope(ApiScope::ScoutWrite)?;

    let opts = body.map(|Json(b)| b).unwrap_or_default();
    let lease_secs = opts
        .lease_seconds
        .unwrap_or(DEFAULT_SCOUT_LEASE_SECS)
        .clamp(60, 7200);
    let now_dt = Utc::now();
    let now = now_dt.to_rfc3339();
    let locked_until = (now_dt + Duration::seconds(lease_secs)).to_rfc3339();
    let (_, _, actor_label) = principal.actor_tuple();

    let mut tx = state.pool.begin_with("BEGIN IMMEDIATE").await?;
    let picked: Option<(String,)> = sqlx::query_as(
        "SELECT id FROM company_scrape_requests \
         WHERE status = 'pending' OR (status = 'in_progress' AND locked_until <= ?) \
         ORDER BY CASE WHEN priority = 'urgent' THEN 0 ELSE 1 END ASC, created_at ASC LIMIT 1",
    )
    .bind(&now)
    .fetch_optional(&mut *tx)
    .await?;

    let Some((req_id,)) = picked else {
        tx.commit().await?;
        return Ok(StatusCode::NO_CONTENT.into_response());
    };

    sqlx::query(
        "UPDATE company_scrape_requests \
         SET status = 'in_progress', locked_by = ?, locked_until = ?, updated_at = ? \
         WHERE id = ? AND (status = 'pending' OR (status = 'in_progress' AND locked_until <= ?))",
    )
    .bind(&actor_label)
    .bind(&locked_until)
    .bind(&now)
    .bind(&req_id)
    .bind(&now)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    let dto = row_to_dto(fetch_scout_row(&state.pool, &req_id).await?);
    Ok((StatusCode::OK, Json(dto)).into_response())
}

#[utoipa::path(
    post,
    path = "/api/v1/scout/requests/{id}/claim",
    tag = "Scout",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Scout request ID")),
    request_body(content = Option<ClaimScoutRequest>),
    responses(
        (status = 200, description = "Request claimed", body = CompanyScrapeRequestDto),
        (status = 409, description = "Already claimed or completed")
    )
)]
pub async fn claim_scout_request(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    body: Option<Json<ClaimScoutRequest>>,
) -> Result<Json<CompanyScrapeRequestDto>, AppError> {
    principal.require_scope(ApiScope::ScoutWrite)?;
    let opts = body.map(|Json(b)| b).unwrap_or_default();
    let lease_secs = opts
        .lease_seconds
        .unwrap_or(DEFAULT_SCOUT_LEASE_SECS)
        .clamp(60, 7200);
    let now_dt = Utc::now();
    let now = now_dt.to_rfc3339();
    let locked_until = (now_dt + Duration::seconds(lease_secs)).to_rfc3339();
    let (_, _, actor_label) = principal.actor_tuple();

    let existing = fetch_scout_row(&state.pool, &id).await?;
    if existing.status == "completed" {
        return Err(AppError::Conflict(
            "Request ini sudah selesai (completed).".to_string(),
        ));
    }

    let res = sqlx::query(
        "UPDATE company_scrape_requests \
         SET status = 'in_progress', locked_by = ?, locked_until = ?, updated_at = ? \
         WHERE id = ? AND (status IN ('pending', 'failed') OR (status = 'in_progress' AND locked_until <= ?))",
    )
    .bind(&actor_label)
    .bind(&locked_until)
    .bind(&now)
    .bind(&id)
    .bind(&now)
    .execute(&state.pool)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::Conflict(
            "Request sedang dikerjakan oleh Scout Agent lain.".to_string(),
        ));
    }

    Ok(Json(row_to_dto(fetch_scout_row(&state.pool, &id).await?)))
}

#[utoipa::path(
    post,
    path = "/api/v1/scout/requests/{id}/submit",
    tag = "Scout",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Scout request ID")),
    request_body = SubmitScoutResultRequest,
    responses(
        (status = 200, description = "Company scrape result saved", body = CompanyScrapeRequestDto),
        (status = 400, description = "Invalid profile or source URL")
    )
)]
pub async fn submit_scout_result(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    Json(payload): Json<SubmitScoutResultRequest>,
) -> Result<Json<CompanyScrapeRequestDto>, AppError> {
    principal.require_scope(ApiScope::ScoutWrite)?;
    let row = fetch_scout_row(&state.pool, &id).await?;

    if payload.result_profile.official_name.trim().is_empty() {
        return Err(AppError::BadRequest(
            "Field 'result_profile.official_name' wajib diisi.".to_string(),
        ));
    }
    validate_source_urls(&payload.sources)?;

    let apply_now = payload.apply_to_order.unwrap_or(false) && row.order_id.is_some();
    if apply_now {
        principal.require_scope(ApiScope::OrdersWrite)?;
    }

    let summary = payload
        .result_summary
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            auto_summary_from_profile(&payload.result_profile, payload.sources.len())
        });
    let profile_json =
        serde_json::to_string(&payload.result_profile).unwrap_or_else(|_| "{}".to_string());
    let sources_json = serde_json::to_string(&payload.sources).unwrap_or_else(|_| "[]".to_string());
    let scrape_method = payload
        .scrape_method
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "external_agent".to_string());
    let raw_excerpt = payload
        .raw_excerpt
        .map(|s| s.chars().take(4000).collect::<String>());
    let llm_used = if payload.llm_used.unwrap_or(false) {
        1i64
    } else {
        0i64
    };
    let now = Utc::now().to_rfc3339();

    sqlx::query(
        "UPDATE company_scrape_requests \
         SET status = 'completed', locked_by = NULL, locked_until = NULL, \
             result_profile_json = ?, result_summary = ?, sources_json = ?, \
             raw_excerpt = ?, scrape_method = ?, llm_used = ?, last_error = NULL, \
             completed_at = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(&profile_json)
    .bind(&summary)
    .bind(&sources_json)
    .bind(&raw_excerpt)
    .bind(&scrape_method)
    .bind(llm_used)
    .bind(&now)
    .bind(&now)
    .bind(&id)
    .execute(&state.pool)
    .await?;

    if apply_now {
        if let Some(ref oid) = row.order_id {
            let intel_block =
                format_company_profile_for_notes(&payload.result_profile, &payload.sources);
            let _ = apply_company_intel_to_order(
                &state,
                oid,
                &id,
                &row.company_name,
                &intel_block,
                &principal,
            )
            .await?;
        }
    }

    Ok(Json(row_to_dto(fetch_scout_row(&state.pool, &id).await?)))
}

#[utoipa::path(
    post,
    path = "/api/v1/scout/requests/{id}/fail",
    tag = "Scout",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Scout request ID")),
    request_body = FailScoutRequest,
    responses(
        (status = 200, description = "Request marked as failed", body = CompanyScrapeRequestDto)
    )
)]
pub async fn fail_scout_request(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    Json(payload): Json<FailScoutRequest>,
) -> Result<Json<CompanyScrapeRequestDto>, AppError> {
    principal.require_scope(ApiScope::ScoutWrite)?;
    let _ = fetch_scout_row(&state.pool, &id).await?;
    let err_msg: String = payload.error.trim().chars().take(600).collect();
    let now = Utc::now().to_rfc3339();

    sqlx::query(
        "UPDATE company_scrape_requests \
         SET status = 'failed', locked_by = NULL, locked_until = NULL, \
             last_error = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(&err_msg)
    .bind(&now)
    .bind(&id)
    .execute(&state.pool)
    .await?;

    Ok(Json(row_to_dto(fetch_scout_row(&state.pool, &id).await?)))
}

#[utoipa::path(
    post,
    path = "/api/v1/scout/requests/{id}/release",
    tag = "Scout",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Scout request ID")),
    responses(
        (status = 200, description = "Lease released back to pending", body = CompanyScrapeRequestDto)
    )
)]
pub async fn release_scout_request(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<CompanyScrapeRequestDto>, AppError> {
    principal.require_scope(ApiScope::ScoutWrite)?;
    let _ = fetch_scout_row(&state.pool, &id).await?;
    let now = Utc::now().to_rfc3339();

    sqlx::query(
        "UPDATE company_scrape_requests \
         SET status = 'pending', locked_by = NULL, locked_until = NULL, updated_at = ? \
         WHERE id = ? AND status = 'in_progress'",
    )
    .bind(&now)
    .bind(&id)
    .execute(&state.pool)
    .await?;

    Ok(Json(row_to_dto(fetch_scout_row(&state.pool, &id).await?)))
}

#[utoipa::path(
    post,
    path = "/api/v1/scout/requests/{id}/run",
    tag = "Scout",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Scout request ID")),
    responses(
        (status = 200, description = "Built-in scrape executed", body = CompanyScrapeRequestDto),
        (status = 400, description = "Blocked SSRF URL")
    )
)]
pub async fn run_scout_request(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<CompanyScrapeRequestDto>, AppError> {
    principal.require_any_scope(&[ApiScope::ScoutWrite, ApiScope::OrdersWrite])?;
    let updated = run_builtin_and_persist(&state, &id).await?;
    Ok(Json(updated))
}

#[utoipa::path(
    post,
    path = "/api/v1/scout/requests/{id}/apply-to-order",
    tag = "Scout",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Scout request ID")),
    responses(
        (status = 200, description = "Company intel applied to order raw_notes", body = ApplyScoutToOrderResponse),
        (status = 409, description = "Request not completed or not linked to an order")
    )
)]
pub async fn apply_scout_to_order(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<ApplyScoutToOrderResponse>, AppError> {
    principal.require_scope(ApiScope::OrdersWrite)?;
    let row = fetch_scout_row(&state.pool, &id).await?;
    let order_id = row.order_id.clone().ok_or_else(|| {
        AppError::Conflict("Request Scout ini tidak terhubung ke order mana pun.".to_string())
    })?;
    if row.status != "completed" {
        return Err(AppError::Conflict(
            "Hasil Scout belum selesai (status wajib 'completed').".to_string(),
        ));
    }
    let profile: CompanyProfileDto = row
        .result_profile_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .ok_or_else(|| {
            AppError::Conflict(
                "Data profil perusahaan belum tersedia pada request ini.".to_string(),
            )
        })?;
    let sources: Vec<ScoutSourceDto> = serde_json::from_str(&row.sources_json).unwrap_or_default();

    let intel_block = format_company_profile_for_notes(&profile, &sources);
    let order = apply_company_intel_to_order(
        &state,
        &order_id,
        &id,
        &row.company_name,
        &intel_block,
        &principal,
    )
    .await?;
    let request = row_to_dto(fetch_scout_row(&state.pool, &id).await?);

    Ok(Json(ApplyScoutToOrderResponse { request, order }))
}

#[utoipa::path(
    delete,
    path = "/api/v1/scout/requests/{id}",
    tag = "Scout",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Scout request ID")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 404, description = "Not found")
    )
)]
pub async fn delete_scout_request(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    principal.require_scope(ApiScope::ScoutWrite)?;
    let res = sqlx::query("DELETE FROM company_scrape_requests WHERE id = ?")
        .bind(&id)
        .execute(&state.pool)
        .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound(
            "Request Divisi Scout tidak ditemukan".to_string(),
        ));
    }
    Ok(StatusCode::NO_CONTENT)
}
