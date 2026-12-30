use std::collections::{HashMap, HashSet};

use axum::{
    extract::{Multipart, Path, Query, Request, State},
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, Duration, Utc};
use serde_json::json;
use sqlx::{QueryBuilder, Sqlite};
use uuid::Uuid;

use crate::{
    auth::Principal,
    db::record_activity,
    error::AppError,
    media::{sanitize_filename, validate_image_bytes, ValidatedImage},
    models::{
        ActivityDto, ApiScope, AspectRatio, CarouselDetailDto, CarouselDto, CarouselListResponse,
        CarouselStatus, ClaimNextRequest, ClaimRequest, CreateCarouselJson, ListCarouselsQuery,
        PermissionGateType, PermissionStatus, ReorderSlidesRequest, ReportFailedRequest,
        ReportPublishedRequest, SlideDto, StatsResponse, StatusCounts, UpdateCarouselRequest,
        UpdateSlideRequest,
    },
    routes::permissions::{auto_resolve_pending_permissions, upsert_pending_permission},
    AppState,
};

#[derive(sqlx::FromRow)]
struct CarouselRow {
    id: String,
    external_id: Option<String>,
    title: String,
    caption: String,
    hashtags: String,
    category: Option<String>,
    tags: String,
    notes: String,
    aspect_ratio: String,
    status: String,
    scheduled_at: Option<String>,
    locked_by: Option<String>,
    locked_until: Option<String>,
    ig_post_id: Option<String>,
    ig_permalink: Option<String>,
    last_error: Option<String>,
    created_by: String,
    created_at: String,
    updated_at: String,
    published_at: Option<String>,
}

#[derive(sqlx::FromRow)]
struct SlideRow {
    id: String,
    carousel_id: String,
    position: i64,
    storage_key: String,
    filename: String,
    mime_type: String,
    size_bytes: i64,
    width: i64,
    height: i64,
    alt_text: String,
    created_at: String,
}

#[derive(sqlx::FromRow)]
struct ActivityRow {
    id: String,
    carousel_id: String,
    actor_type: String,
    actor_id: String,
    actor_label: String,
    action: String,
    details: String,
    created_at: String,
}

struct PendingSlide {
    filename: String,
    bytes: Vec<u8>,
    meta: ValidatedImage,
    alt_text: String,
}

fn slide_row_to_dto(row: SlideRow, state: &AppState) -> SlideDto {
    let url = state.storage.public_url(&row.storage_key);
    SlideDto {
        id: row.id,
        carousel_id: row.carousel_id,
        position: row.position,
        storage_key: row.storage_key,
        url,
        filename: row.filename,
        mime_type: row.mime_type,
        size_bytes: row.size_bytes,
        width: row.width,
        height: row.height,
        alt_text: row.alt_text,
        created_at: row.created_at,
    }
}

fn carousel_row_to_dto(row: CarouselRow, slides: Vec<SlideDto>) -> CarouselDto {
    CarouselDto {
        id: row.id,
        external_id: row.external_id,
        title: row.title,
        caption: row.caption,
        hashtags: serde_json::from_str(&row.hashtags).unwrap_or_default(),
        category: row.category,
        tags: serde_json::from_str(&row.tags).unwrap_or_default(),
        notes: row.notes,
        aspect_ratio: AspectRatio::from_db(&row.aspect_ratio),
        status: CarouselStatus::from_db(&row.status),
        scheduled_at: row.scheduled_at,
        locked_by: row.locked_by,
        locked_until: row.locked_until,
        ig_post_id: row.ig_post_id,
        ig_permalink: row.ig_permalink,
        last_error: row.last_error,
        created_by: row.created_by,
        created_at: row.created_at,
        updated_at: row.updated_at,
        published_at: row.published_at,
        slides,
    }
}

fn activity_row_to_dto(row: ActivityRow) -> ActivityDto {
    ActivityDto {
        id: row.id,
        carousel_id: row.carousel_id,
        actor_type: row.actor_type,
        actor_id: row.actor_id,
        actor_label: row.actor_label,
        action: row.action,
        details: serde_json::from_str(&row.details).unwrap_or_else(|_| json!({})),
        created_at: row.created_at,
    }
}

pub async fn fetch_carousel_detail_pub(
    state: &AppState,
    id: &str,
) -> Result<CarouselDetailDto, AppError> {
    fetch_carousel_detail(state, id).await
}

async fn fetch_carousel_detail(state: &AppState, id: &str) -> Result<CarouselDetailDto, AppError> {
    let row: CarouselRow = sqlx::query_as(
        "SELECT id, external_id, title, caption, hashtags, category, tags, notes, aspect_ratio, \
         status, scheduled_at, locked_by, locked_until, ig_post_id, ig_permalink, last_error, \
         created_by, created_at, updated_at, published_at FROM carousels WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Carousel not found".to_string()))?;

    let slide_rows: Vec<SlideRow> = sqlx::query_as(
        "SELECT id, carousel_id, position, storage_key, filename, mime_type, size_bytes, \
         width, height, alt_text, created_at FROM carousel_slides \
         WHERE carousel_id = ? ORDER BY position ASC",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;

    let activity_rows: Vec<ActivityRow> = sqlx::query_as(
        "SELECT id, carousel_id, actor_type, actor_id, actor_label, action, details, created_at \
         FROM carousel_activities WHERE carousel_id = ? ORDER BY created_at DESC LIMIT 100",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;

    let slides = slide_rows
        .into_iter()
        .map(|s| slide_row_to_dto(s, state))
        .collect();
    let activities = activity_rows.into_iter().map(activity_row_to_dto).collect();

    Ok(CarouselDetailDto {
        carousel: carousel_row_to_dto(row, slides),
        activities,
    })
}

async fn fetch_slides_for_carousels(
    state: &AppState,
    carousel_ids: &[String],
) -> Result<HashMap<String, Vec<SlideDto>>, AppError> {
    let mut map: HashMap<String, Vec<SlideDto>> = HashMap::new();
    if carousel_ids.is_empty() {
        return Ok(map);
    }

    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
        "SELECT id, carousel_id, position, storage_key, filename, mime_type, size_bytes, \
         width, height, alt_text, created_at FROM carousel_slides WHERE carousel_id IN (",
    );
    let mut separated = qb.separated(", ");
    for cid in carousel_ids {
        separated.push_bind(cid);
    }
    separated.push_unseparated(") ORDER BY position ASC");

    let rows: Vec<SlideRow> = qb.build_query_as().fetch_all(&state.pool).await?;
    for row in rows {
        let cid = row.carousel_id.clone();
        map.entry(cid)
            .or_default()
            .push(slide_row_to_dto(row, state));
    }

    Ok(map)
}

fn normalize_rfc3339(raw: &str, field: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("now") {
        return Ok(Utc::now().to_rfc3339());
    }
    DateTime::parse_from_rfc3339(trimmed)
        .map(|dt| dt.with_timezone(&Utc).to_rfc3339())
        .map_err(|_| {
            AppError::BadRequest(format!("Invalid RFC3339 timestamp for '{field}': {raw}"))
        })
}

fn parse_string_list_field(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.starts_with('[') {
        if let Ok(vec) = serde_json::from_str::<Vec<String>>(trimmed) {
            return vec
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
    }
    trimmed
        .split([',', '\n'])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

#[utoipa::path(
    get,
    path = "/api/v1/stats",
    tag = "Carousels",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Pipeline statistics", body = StatsResponse),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn get_stats(
    State(state): State<AppState>,
    principal: Principal,
) -> Result<Json<StatsResponse>, AppError> {
    principal.require_scope(ApiScope::CarouselsRead)?;

    let status_rows: Vec<(String, i64)> =
        sqlx::query_as("SELECT status, COUNT(*) FROM carousels GROUP BY status")
            .fetch_all(&state.pool)
            .await?;

    let mut counts = StatusCounts {
        draft: 0,
        in_review: 0,
        ready: 0,
        publishing: 0,
        published: 0,
        failed: 0,
        archived: 0,
    };
    let mut total_carousels = 0;

    for (status, count) in status_rows {
        total_carousels += count;
        match status.as_str() {
            "draft" => counts.draft = count,
            "in_review" => counts.in_review = count,
            "ready" => counts.ready = count,
            "publishing" => counts.publishing = count,
            "published" => counts.published = count,
            "failed" => counts.failed = count,
            "archived" => counts.archived = count,
            _ => {}
        }
    }

    let (total_slides, total_storage_bytes): (i64, i64) =
        sqlx::query_as("SELECT COUNT(*), COALESCE(SUM(size_bytes), 0) FROM carousel_slides")
            .fetch_one(&state.pool)
            .await?;

    let now = Utc::now().to_rfc3339();
    let (ready_due_count,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM carousels WHERE status = 'ready' \
         AND (scheduled_at IS NULL OR scheduled_at <= ?)",
    )
    .bind(&now)
    .fetch_one(&state.pool)
    .await?;

    let (stuck_publishing_count,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM carousels WHERE status = 'publishing' \
         AND locked_until IS NOT NULL AND locked_until <= ?",
    )
    .bind(&now)
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(StatsResponse {
        total_carousels,
        total_slides,
        total_storage_bytes,
        ready_due_count,
        stuck_publishing_count,
        by_status: counts,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/carousels",
    tag = "Carousels",
    security(("bearer_auth" = [])),
    params(ListCarouselsQuery),
    responses(
        (status = 200, description = "Paginated list of carousels", body = CarouselListResponse),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn list_carousels(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<ListCarouselsQuery>,
) -> Result<Json<CarouselListResponse>, AppError> {
    principal.require_scope(ApiScope::CarouselsRead)?;

    let limit = query.limit.unwrap_or(50).clamp(1, 100);
    let offset = query.offset.unwrap_or(0).max(0);

    let statuses: Vec<String> = query
        .status
        .as_deref()
        .map(|raw| {
            raw.split(',')
                .filter_map(CarouselStatus::parse)
                .map(|s| s.as_str().to_string())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    if query.status.is_some() && statuses.is_empty() {
        return Err(AppError::BadRequest(
            "Invalid status filter value".to_string(),
        ));
    }

    let due_before = match query.due_before.as_deref() {
        Some(raw) if !raw.trim().is_empty() => Some(normalize_rfc3339(raw, "due_before")?),
        _ => None,
    };

    let search = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s.to_lowercase()));

    let category = query
        .category
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let tag_pattern = query
        .tag
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%\"{}\"%", s.replace('"', "")));

    let apply_filters = |qb: &mut QueryBuilder<Sqlite>| {
        qb.push(" WHERE 1=1");
        if !statuses.is_empty() {
            qb.push(" AND status IN (");
            let mut sep = qb.separated(", ");
            for st in &statuses {
                sep.push_bind(st.clone());
            }
            sep.push_unseparated(")");
        }
        if let Some(ref pat) = search {
            qb.push(" AND (LOWER(title) LIKE ")
                .push_bind(pat.clone())
                .push(" OR LOWER(caption) LIKE ")
                .push_bind(pat.clone())
                .push(" OR LOWER(notes) LIKE ")
                .push_bind(pat.clone())
                .push(" OR LOWER(COALESCE(category, '')) LIKE ")
                .push_bind(pat.clone())
                .push(")");
        }
        if let Some(ref cat) = category {
            qb.push(" AND LOWER(COALESCE(category, '')) = LOWER(")
                .push_bind(cat.clone())
                .push(")");
        }
        if let Some(ref tpat) = tag_pattern {
            qb.push(" AND LOWER(tags) LIKE LOWER(")
                .push_bind(tpat.clone())
                .push(")");
        }
        if let Some(ref due) = due_before {
            qb.push(" AND (scheduled_at IS NULL OR scheduled_at <= ")
                .push_bind(due.clone())
                .push(")");
        }
    };

    let mut count_qb: QueryBuilder<Sqlite> = QueryBuilder::new("SELECT COUNT(*) FROM carousels");
    apply_filters(&mut count_qb);
    let (total,): (i64,) = count_qb.build_query_as().fetch_one(&state.pool).await?;

    let mut data_qb: QueryBuilder<Sqlite> = QueryBuilder::new(
        "SELECT id, external_id, title, caption, hashtags, category, tags, notes, aspect_ratio, \
         status, scheduled_at, locked_by, locked_until, ig_post_id, ig_permalink, last_error, \
         created_by, created_at, updated_at, published_at FROM carousels",
    );
    apply_filters(&mut data_qb);

    match query.sort.as_deref() {
        Some("scheduled_asc") => {
            data_qb.push(" ORDER BY CASE WHEN scheduled_at IS NULL THEN 1 ELSE 0 END, scheduled_at ASC, created_at ASC");
        }
        Some("created_desc") => {
            data_qb.push(" ORDER BY created_at DESC");
        }
        _ => {
            data_qb.push(" ORDER BY updated_at DESC");
        }
    }

    data_qb
        .push(" LIMIT ")
        .push_bind(limit)
        .push(" OFFSET ")
        .push_bind(offset);

    let rows: Vec<CarouselRow> = data_qb.build_query_as().fetch_all(&state.pool).await?;
    let ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
    let mut slides_map = fetch_slides_for_carousels(&state, &ids).await?;

    let items = rows
        .into_iter()
        .map(|row| {
            let slides = slides_map.remove(&row.id).unwrap_or_default();
            carousel_row_to_dto(row, slides)
        })
        .collect();

    Ok(Json(CarouselListResponse {
        items,
        total,
        limit,
        offset,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/carousels",
    tag = "Carousels",
    security(("bearer_auth" = [])),
    request_body(
        content(
            (CreateCarouselJson = "application/json"),
            (String = "multipart/form-data")
        ),
        description = "Accepts JSON draft or multipart/form-data with metadata fields and slide image files (`slides`)"
    ),
    responses(
        (status = 201, description = "Carousel created", body = CarouselDetailDto),
        (status = 200, description = "Idempotent replay via external_id", body = CarouselDetailDto),
        (status = 400, description = "Validation error"),
        (status = 413, description = "Slide file too large")
    )
)]
pub async fn create_carousel(
    State(state): State<AppState>,
    principal: Principal,
    request: Request,
) -> Result<Response, AppError> {
    principal.require_scope(ApiScope::CarouselsWrite)?;

    let content_type = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();

    let (payload, pending_slides) = if content_type.starts_with("multipart/form-data") {
        let multipart =
            <Multipart as axum::extract::FromRequest<AppState>>::from_request(request, &state)
                .await
                .map_err(|e| AppError::BadRequest(format!("Invalid multipart payload: {e}")))?;
        parse_create_multipart(
            multipart,
            state.config.max_slide_bytes,
            state.config.max_slides_per_carousel,
        )
        .await?
    } else {
        let Json(json_body) =
            <Json<CreateCarouselJson> as axum::extract::FromRequest<AppState>>::from_request(
                request, &state,
            )
            .await
            .map_err(|e| AppError::BadRequest(format!("Invalid JSON payload: {e}")))?;
        (json_body, Vec::new())
    };

    let title = payload.title.trim().to_string();
    if title.is_empty() {
        return Err(AppError::BadRequest("title is required".to_string()));
    }

    let external_id = payload
        .external_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    // Idempotency check BEFORE uploading any slides to R2/local storage.
    if let Some(ref ext_id) = external_id {
        if let Some((existing_id,)) =
            sqlx::query_as::<_, (String,)>("SELECT id FROM carousels WHERE external_id = ?")
                .bind(ext_id)
                .fetch_optional(&state.pool)
                .await?
        {
            let detail = fetch_carousel_detail(&state, &existing_id).await?;
            let mut resp = (StatusCode::OK, Json(detail)).into_response();
            resp.headers_mut()
                .insert("X-Idempotent-Replay", HeaderValue::from_static("true"));
            return Ok(resp);
        }
    }

    let status = match payload.status.unwrap_or(CarouselStatus::Draft) {
        CarouselStatus::Draft => CarouselStatus::Draft,
        CarouselStatus::InReview => CarouselStatus::InReview,
        CarouselStatus::Ready => CarouselStatus::Ready,
        other => {
            return Err(AppError::BadRequest(format!(
                "Initial carousel status must be draft, in_review, or ready (got '{}')",
                other.as_str()
            )));
        }
    };

    let scheduled_at = match payload.scheduled_at.as_deref() {
        Some(raw) if !raw.trim().is_empty() => Some(normalize_rfc3339(raw, "scheduled_at")?),
        _ => None,
    };

    let carousel_id = Uuid::now_v7().to_string();
    let aspect_ratio = payload.aspect_ratio.unwrap_or(AspectRatio::Portrait4x5);
    let hashtags_json =
        serde_json::to_string(&payload.hashtags).unwrap_or_else(|_| "[]".to_string());
    let tags_json = serde_json::to_string(&payload.tags).unwrap_or_else(|_| "[]".to_string());
    let category = payload
        .category
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    // Upload all validated slides first; clean up on partial failure.
    let mut uploaded_records: Vec<(String, String, i64, String, PendingSlide)> = Vec::new();
    for (idx, slide) in pending_slides.into_iter().enumerate() {
        let slide_id = Uuid::now_v7().to_string();
        let storage_key = format!("carousels/{carousel_id}/{slide_id}.{}", slide.meta.ext);
        if let Err(err) = state
            .storage
            .put_object(&storage_key, slide.bytes.clone(), slide.meta.mime_type)
            .await
        {
            for (_, _, _, prev_key, _) in &uploaded_records {
                let _ = state.storage.delete_object(prev_key).await;
            }
            return Err(err);
        }
        uploaded_records.push((
            slide_id,
            carousel_id.clone(),
            idx as i64,
            storage_key,
            slide,
        ));
    }

    let mut tx = state.pool.begin().await?;
    let insert_res = sqlx::query(
        "INSERT INTO carousels (id, external_id, title, caption, hashtags, category, tags, notes, \
         aspect_ratio, status, scheduled_at, created_by, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&carousel_id)
    .bind(&external_id)
    .bind(&title)
    .bind(&payload.caption)
    .bind(&hashtags_json)
    .bind(&category)
    .bind(&tags_json)
    .bind(&payload.notes)
    .bind(aspect_ratio.as_str())
    .bind(status.as_str())
    .bind(&scheduled_at)
    .bind(&actor_label)
    .bind(&now)
    .bind(&now)
    .execute(&mut *tx)
    .await;

    if let Err(err) = insert_res {
        for (_, _, _, key, _) in &uploaded_records {
            let _ = state.storage.delete_object(key).await;
        }
        return Err(err.into());
    }

    let slide_count = uploaded_records.len();
    for (slide_id, cid, position, storage_key, slide) in uploaded_records {
        sqlx::query(
            "INSERT INTO carousel_slides (id, carousel_id, position, storage_key, filename, \
             mime_type, size_bytes, width, height, alt_text, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&slide_id)
        .bind(&cid)
        .bind(position)
        .bind(&storage_key)
        .bind(&slide.filename)
        .bind(slide.meta.mime_type)
        .bind(slide.meta.size_bytes)
        .bind(slide.meta.width)
        .bind(slide.meta.height)
        .bind(&slide.alt_text)
        .bind(&now)
        .execute(&mut *tx)
        .await?;
    }

    record_activity(
        &mut *tx,
        &carousel_id,
        actor_type,
        &actor_id,
        &actor_label,
        "created",
        json!({
            "status": status.as_str(),
            "slide_count": slide_count,
            "external_id": external_id
        }),
    )
    .await?;

    let notify_review = if status == CarouselStatus::InReview {
        let perm_title = format!("Review Carousel IG: {title}");
        let perm_summary =
            format!("{slide_count} slide menunggu approval untuk masuk Ready Queue.");
        let perm_payload = json!({ "status": "in_review", "slide_count": slide_count, "caption": payload.caption });
        upsert_pending_permission(
            &mut tx,
            PermissionGateType::CarouselPublish,
            "carousel",
            &carousel_id,
            &perm_title,
            &perm_summary,
            perm_payload.clone(),
            &actor_label,
        )
        .await?;
        Some((perm_title, perm_summary, perm_payload))
    } else {
        None
    };

    tx.commit().await?;

    if let Some((perm_title, perm_summary, perm_payload)) = notify_review {
        crate::telegram::spawn_notify_permission(
            state.clone(),
            PermissionGateType::CarouselPublish,
            "carousel".to_string(),
            carousel_id.clone(),
            perm_title,
            perm_summary,
            perm_payload,
            actor_label,
        );
    }

    let detail = fetch_carousel_detail(&state, &carousel_id).await?;
    Ok((StatusCode::CREATED, Json(detail)).into_response())
}

async fn parse_create_multipart(
    mut multipart: Multipart,
    max_slide_bytes: usize,
    max_slides: usize,
) -> Result<(CreateCarouselJson, Vec<PendingSlide>), AppError> {
    let mut base: Option<CreateCarouselJson> = None;
    let mut external_id: Option<String> = None;
    let mut title: Option<String> = None;
    let mut caption: Option<String> = None;
    let mut hashtags: Option<Vec<String>> = None;
    let mut category: Option<String> = None;
    let mut tags: Option<Vec<String>> = None;
    let mut notes: Option<String> = None;
    let mut aspect_ratio: Option<AspectRatio> = None;
    let mut status: Option<CarouselStatus> = None;
    let mut scheduled_at: Option<String> = None;
    let mut alt_texts: Vec<String> = Vec::new();
    let mut raw_slides: Vec<(String, Vec<u8>)> = Vec::new();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Failed to read multipart field: {e}")))?
    {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "metadata" => {
                let text = field
                    .text()
                    .await
                    .map_err(|e| AppError::BadRequest(format!("Invalid metadata field: {e}")))?;
                let parsed: CreateCarouselJson = serde_json::from_str(&text).map_err(|e| {
                    AppError::BadRequest(format!("metadata field must be valid JSON: {e}"))
                })?;
                base = Some(parsed);
            }
            "title" => title = Some(field.text().await.map_err(bad_field)?),
            "caption" => caption = Some(field.text().await.map_err(bad_field)?),
            "hashtags" => {
                hashtags = Some(parse_string_list_field(
                    &field.text().await.map_err(bad_field)?,
                ))
            }
            "category" => category = Some(field.text().await.map_err(bad_field)?),
            "tags" => {
                tags = Some(parse_string_list_field(
                    &field.text().await.map_err(bad_field)?,
                ))
            }
            "notes" => notes = Some(field.text().await.map_err(bad_field)?),
            "external_id" => external_id = Some(field.text().await.map_err(bad_field)?),
            "scheduled_at" => scheduled_at = Some(field.text().await.map_err(bad_field)?),
            "aspect_ratio" => {
                let val = field.text().await.map_err(bad_field)?;
                if !val.trim().is_empty() {
                    aspect_ratio = Some(AspectRatio::parse(&val).ok_or_else(|| {
                        AppError::BadRequest(format!(
                            "Invalid aspect_ratio '{val}'; use '4:5' or '1:1'"
                        ))
                    })?);
                }
            }
            "status" => {
                let val = field.text().await.map_err(bad_field)?;
                if !val.trim().is_empty() {
                    status =
                        Some(CarouselStatus::parse(&val).ok_or_else(|| {
                            AppError::BadRequest(format!("Invalid status '{val}'"))
                        })?);
                }
            }
            "alt_texts" => {
                let val = field.text().await.map_err(bad_field)?;
                alt_texts = parse_string_list_field(&val);
            }
            "slides" | "slides[]" | "files" | "file" | "slide" => {
                if raw_slides.len() >= max_slides {
                    return Err(AppError::BadRequest(format!(
                        "A carousel can contain at most {max_slides} slides"
                    )));
                }
                let fallback = format!("slide-{}.png", raw_slides.len() + 1);
                let filename = sanitize_filename(field.file_name(), &fallback);
                let data = field
                    .bytes()
                    .await
                    .map_err(|e| AppError::BadRequest(format!("Failed reading slide bytes: {e}")))?
                    .to_vec();
                raw_slides.push((filename, data));
            }
            _ => {
                // Ignore unknown optional form fields
            }
        }
    }

    let mut payload = base.unwrap_or(CreateCarouselJson {
        external_id: None,
        title: String::new(),
        caption: String::new(),
        hashtags: Vec::new(),
        category: None,
        tags: Vec::new(),
        notes: String::new(),
        aspect_ratio: None,
        status: None,
        scheduled_at: None,
    });

    if let Some(v) = external_id {
        payload.external_id = Some(v);
    }
    if let Some(v) = title {
        payload.title = v;
    }
    if let Some(v) = caption {
        payload.caption = v;
    }
    if let Some(v) = hashtags {
        payload.hashtags = v;
    }
    if let Some(v) = category {
        payload.category = Some(v);
    }
    if let Some(v) = tags {
        payload.tags = v;
    }
    if let Some(v) = notes {
        payload.notes = v;
    }
    if let Some(v) = aspect_ratio {
        payload.aspect_ratio = Some(v);
    }
    if let Some(v) = status {
        payload.status = Some(v);
    }
    if let Some(v) = scheduled_at {
        payload.scheduled_at = Some(v);
    }

    let mut pending_slides = Vec::with_capacity(raw_slides.len());
    for (idx, (filename, bytes)) in raw_slides.into_iter().enumerate() {
        let meta = validate_image_bytes(&bytes, max_slide_bytes)?;
        let alt_text = alt_texts.get(idx).cloned().unwrap_or_default();
        pending_slides.push(PendingSlide {
            filename,
            bytes,
            meta,
            alt_text,
        });
    }

    Ok((payload, pending_slides))
}

fn bad_field(e: axum::extract::multipart::MultipartError) -> AppError {
    AppError::BadRequest(format!("Invalid multipart text field: {e}"))
}

#[utoipa::path(
    get,
    path = "/api/v1/carousels/{id}",
    tag = "Carousels",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Carousel ID")),
    responses(
        (status = 200, description = "Carousel detail with slides and activity log", body = CarouselDetailDto),
        (status = 404, description = "Not found")
    )
)]
pub async fn get_carousel(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<CarouselDetailDto>, AppError> {
    principal.require_scope(ApiScope::CarouselsRead)?;
    Ok(Json(fetch_carousel_detail(&state, &id).await?))
}

#[utoipa::path(
    patch,
    path = "/api/v1/carousels/{id}",
    tag = "Carousels",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Carousel ID")),
    request_body = UpdateCarouselRequest,
    responses(
        (status = 200, description = "Updated carousel", body = CarouselDetailDto),
        (status = 404, description = "Not found")
    )
)]
pub async fn update_carousel(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    Json(payload): Json<UpdateCarouselRequest>,
) -> Result<Json<CarouselDetailDto>, AppError> {
    principal.require_scope(ApiScope::CarouselsWrite)?;

    let existing: CarouselRow = sqlx::query_as(
        "SELECT id, external_id, title, caption, hashtags, category, tags, notes, aspect_ratio, \
         status, scheduled_at, locked_by, locked_until, ig_post_id, ig_permalink, last_error, \
         created_by, created_at, updated_at, published_at FROM carousels WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Carousel not found".to_string()))?;

    let title = match payload.title {
        Some(t) => {
            let trimmed = t.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::BadRequest("title cannot be empty".to_string()));
            }
            trimmed
        }
        None => existing.title,
    };

    let external_id = match payload.external_id {
        Some(opt) => opt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        None => existing.external_id,
    };

    let caption = payload.caption.unwrap_or(existing.caption);
    let hashtags_json = match payload.hashtags {
        Some(list) => serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string()),
        None => existing.hashtags,
    };
    let category = match payload.category {
        Some(opt) => opt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        None => existing.category,
    };
    let tags_json = match payload.tags {
        Some(list) => serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string()),
        None => existing.tags,
    };
    let notes = payload.notes.unwrap_or(existing.notes);
    let aspect_ratio = payload
        .aspect_ratio
        .map(|a| a.as_str().to_string())
        .unwrap_or(existing.aspect_ratio);

    let old_status = existing.status;
    let new_status = payload
        .status
        .map(|s| s.as_str().to_string())
        .unwrap_or_else(|| old_status.clone());

    if old_status != new_status {
        if matches!(new_status.as_str(), "publishing" | "published") {
            return Err(AppError::BadRequest(format!(
                "Status '{new_status}' cannot be set via PATCH; use the publish/claim endpoints."
            )));
        }
        let non_admin_allowed = matches!(
            (old_status.as_str(), new_status.as_str()),
            ("draft", "in_review") | ("failed", "in_review")
        );
        if !non_admin_allowed {
            principal.require_admin()?;
        }
    }

    let scheduled_at = match payload.scheduled_at {
        Some(Some(raw)) if !raw.trim().is_empty() => Some(normalize_rfc3339(&raw, "scheduled_at")?),
        Some(_) => None,
        None => existing.scheduled_at,
    };

    let ig_post_id = match payload.ig_post_id {
        Some(opt) => opt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        None => existing.ig_post_id,
    };
    let ig_permalink = match payload.ig_permalink {
        Some(opt) => opt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        None => existing.ig_permalink,
    };

    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE carousels SET external_id = ?, title = ?, caption = ?, hashtags = ?, category = ?, \
         tags = ?, notes = ?, aspect_ratio = ?, status = ?, scheduled_at = ?, ig_post_id = ?, \
         ig_permalink = ?, updated_at = ? WHERE id = ?",
    )
    .bind(&external_id)
    .bind(&title)
    .bind(&caption)
    .bind(&hashtags_json)
    .bind(&category)
    .bind(&tags_json)
    .bind(&notes)
    .bind(&aspect_ratio)
    .bind(&new_status)
    .bind(&scheduled_at)
    .bind(&ig_post_id)
    .bind(&ig_permalink)
    .bind(&now)
    .bind(&id)
    .execute(&mut *tx)
    .await?;

    let mut notify_review = None;
    if old_status != new_status {
        record_activity(
            &mut *tx,
            &id,
            actor_type,
            &actor_id,
            &actor_label,
            "status_changed",
            json!({ "from": old_status, "to": new_status }),
        )
        .await?;

        if new_status == "in_review" {
            let perm_title = format!("Review Carousel IG: {title}");
            let perm_summary = "Carousel masuk review dan menunggu approval sebelum tayang.";
            let perm_payload = json!({ "status": "in_review", "caption": caption });
            upsert_pending_permission(
                &mut tx,
                PermissionGateType::CarouselPublish,
                "carousel",
                &id,
                &perm_title,
                perm_summary,
                perm_payload.clone(),
                &actor_label,
            )
            .await?;
            notify_review = Some((perm_title, perm_summary.to_string(), perm_payload));
        } else if old_status == "in_review" && new_status == "ready" {
            auto_resolve_pending_permissions(
                &mut *tx,
                "carousel",
                &id,
                PermissionGateType::CarouselPublish,
                PermissionStatus::Approved,
                &actor_label,
                Some("Approved directly from Carousel Workbench"),
            )
            .await?;
        } else if old_status == "in_review" && new_status == "draft" {
            auto_resolve_pending_permissions(
                &mut *tx,
                "carousel",
                &id,
                PermissionGateType::CarouselPublish,
                PermissionStatus::Rejected,
                &actor_label,
                Some("Returned to draft"),
            )
            .await?;
        }
    } else {
        record_activity(
            &mut *tx,
            &id,
            actor_type,
            &actor_id,
            &actor_label,
            "updated",
            json!({ "title": title }),
        )
        .await?;
    }

    tx.commit().await?;

    if let Some((perm_title, perm_summary, perm_payload)) = notify_review {
        crate::telegram::spawn_notify_permission(
            state.clone(),
            PermissionGateType::CarouselPublish,
            "carousel".to_string(),
            id.clone(),
            perm_title,
            perm_summary,
            perm_payload,
            actor_label,
        );
    }

    Ok(Json(fetch_carousel_detail(&state, &id).await?))
}

#[utoipa::path(
    delete,
    path = "/api/v1/carousels/{id}",
    tag = "Carousels",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Carousel ID")),
    responses(
        (status = 204, description = "Carousel and its storage objects permanently deleted"),
        (status = 404, description = "Not found")
    )
)]
pub async fn delete_carousel(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    principal.require_scope(ApiScope::CarouselsWrite)?;

    let exists: Option<(String,)> = sqlx::query_as("SELECT id FROM carousels WHERE id = ?")
        .bind(&id)
        .fetch_optional(&state.pool)
        .await?;
    if exists.is_none() {
        return Err(AppError::NotFound("Carousel not found".to_string()));
    }

    let keys: Vec<(String,)> =
        sqlx::query_as("SELECT storage_key FROM carousel_slides WHERE carousel_id = ?")
            .bind(&id)
            .fetch_all(&state.pool)
            .await?;

    for (key,) in keys {
        state.storage.delete_object(&key).await?;
    }

    let mut tx = state.pool.begin().await?;
    sqlx::query("DELETE FROM permission_requests WHERE entity_type = 'carousel' AND entity_id = ?")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM carousels WHERE id = ?")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/api/v1/carousels/{id}/slides",
    tag = "Slides",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Carousel ID")),
    responses(
        (status = 200, description = "Slides added", body = CarouselDetailDto),
        (status = 400, description = "Validation error"),
        (status = 404, description = "Carousel not found")
    )
)]
pub async fn add_slides(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<Json<CarouselDetailDto>, AppError> {
    principal.require_scope(ApiScope::CarouselsWrite)?;

    let exists: Option<(String,)> = sqlx::query_as("SELECT id FROM carousels WHERE id = ?")
        .bind(&id)
        .fetch_optional(&state.pool)
        .await?;
    if exists.is_none() {
        return Err(AppError::NotFound("Carousel not found".to_string()));
    }

    let (current_count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM carousel_slides WHERE carousel_id = ?")
            .bind(&id)
            .fetch_one(&state.pool)
            .await?;

    let mut alt_texts: Vec<String> = Vec::new();
    let mut single_alt: Option<String> = None;
    let mut raw_slides: Vec<(String, Vec<u8>)> = Vec::new();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Failed to read multipart field: {e}")))?
    {
        match field.name().unwrap_or("") {
            "alt_text" => single_alt = Some(field.text().await.map_err(bad_field)?),
            "alt_texts" => {
                alt_texts = parse_string_list_field(&field.text().await.map_err(bad_field)?)
            }
            "slides" | "slides[]" | "files" | "file" | "slide" => {
                if current_count as usize + raw_slides.len() >= state.config.max_slides_per_carousel
                {
                    return Err(AppError::BadRequest(format!(
                        "A carousel can contain at most {} slides",
                        state.config.max_slides_per_carousel
                    )));
                }
                let fallback = format!(
                    "slide-{}.png",
                    current_count as usize + raw_slides.len() + 1
                );
                let filename = sanitize_filename(field.file_name(), &fallback);
                let data = field
                    .bytes()
                    .await
                    .map_err(|e| AppError::BadRequest(format!("Failed reading slide bytes: {e}")))?
                    .to_vec();
                raw_slides.push((filename, data));
            }
            _ => {}
        }
    }

    if raw_slides.is_empty() {
        return Err(AppError::BadRequest(
            "Provide at least one image file in field 'slides' or 'file'".to_string(),
        ));
    }

    let mut pending: Vec<PendingSlide> = Vec::with_capacity(raw_slides.len());
    for (idx, (filename, bytes)) in raw_slides.into_iter().enumerate() {
        let meta = validate_image_bytes(&bytes, state.config.max_slide_bytes)?;
        let alt_text = alt_texts
            .get(idx)
            .cloned()
            .or_else(|| single_alt.clone())
            .unwrap_or_default();
        pending.push(PendingSlide {
            filename,
            bytes,
            meta,
            alt_text,
        });
    }

    let mut uploaded: Vec<(String, i64, String, PendingSlide)> = Vec::new();
    for (idx, slide) in pending.into_iter().enumerate() {
        let slide_id = Uuid::now_v7().to_string();
        let storage_key = format!("carousels/{id}/{slide_id}.{}", slide.meta.ext);
        if let Err(err) = state
            .storage
            .put_object(&storage_key, slide.bytes.clone(), slide.meta.mime_type)
            .await
        {
            for (_, _, prev_key, _) in &uploaded {
                let _ = state.storage.delete_object(prev_key).await;
            }
            return Err(err);
        }
        uploaded.push((slide_id, current_count + idx as i64, storage_key, slide));
    }

    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();
    let added_count = uploaded.len();

    let mut tx = state.pool.begin().await?;
    for (slide_id, position, storage_key, slide) in uploaded {
        sqlx::query(
            "INSERT INTO carousel_slides (id, carousel_id, position, storage_key, filename, \
             mime_type, size_bytes, width, height, alt_text, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&slide_id)
        .bind(&id)
        .bind(position)
        .bind(&storage_key)
        .bind(&slide.filename)
        .bind(slide.meta.mime_type)
        .bind(slide.meta.size_bytes)
        .bind(slide.meta.width)
        .bind(slide.meta.height)
        .bind(&slide.alt_text)
        .bind(&now)
        .execute(&mut *tx)
        .await?;
    }

    sqlx::query("UPDATE carousels SET updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(&id)
        .execute(&mut *tx)
        .await?;

    record_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        "slides_added",
        json!({ "added_count": added_count }),
    )
    .await?;

    tx.commit().await?;

    Ok(Json(fetch_carousel_detail(&state, &id).await?))
}

#[utoipa::path(
    patch,
    path = "/api/v1/carousels/{id}/slides/{slide_id}",
    tag = "Slides",
    security(("bearer_auth" = [])),
    params(
        ("id" = String, Path, description = "Carousel ID"),
        ("slide_id" = String, Path, description = "Slide ID")
    ),
    request_body = UpdateSlideRequest,
    responses(
        (status = 200, description = "Slide updated", body = CarouselDetailDto),
        (status = 404, description = "Slide not found")
    )
)]
pub async fn update_slide(
    State(state): State<AppState>,
    principal: Principal,
    Path((id, slide_id)): Path<(String, String)>,
    Json(payload): Json<UpdateSlideRequest>,
) -> Result<Json<CarouselDetailDto>, AppError> {
    principal.require_scope(ApiScope::CarouselsWrite)?;

    let now = Utc::now().to_rfc3339();
    let res =
        sqlx::query("UPDATE carousel_slides SET alt_text = ? WHERE id = ? AND carousel_id = ?")
            .bind(payload.alt_text.trim())
            .bind(&slide_id)
            .bind(&id)
            .execute(&state.pool)
            .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Slide not found".to_string()));
    }

    sqlx::query("UPDATE carousels SET updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(&id)
        .execute(&state.pool)
        .await?;

    Ok(Json(fetch_carousel_detail(&state, &id).await?))
}

#[utoipa::path(
    get,
    path = "/api/v1/carousels/{id}/slides/{slide_id}/raw",
    tag = "Slides",
    security(("bearer_auth" = [])),
    params(
        ("id" = String, Path, description = "Carousel ID"),
        ("slide_id" = String, Path, description = "Slide ID")
    ),
    responses(
        (status = 200, description = "Raw slide image bytes for client-side JPEG conversion"),
        (status = 404, description = "Slide not found")
    )
)]
pub async fn get_slide_raw(
    State(state): State<AppState>,
    principal: Principal,
    Path((id, slide_id)): Path<(String, String)>,
) -> Result<Response, AppError> {
    principal.require_scope(ApiScope::CarouselsRead)?;

    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT storage_key, mime_type FROM carousel_slides WHERE id = ? AND carousel_id = ?",
    )
    .bind(&slide_id)
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?;

    let (storage_key, mime_type) =
        row.ok_or_else(|| AppError::NotFound("Slide not found".to_string()))?;

    let bytes = state.storage.get_object(&storage_key).await?;
    let content_type = HeaderValue::from_str(&mime_type)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        bytes,
    )
        .into_response())
}

#[utoipa::path(
    put,
    path = "/api/v1/carousels/{id}/slides/{slide_id}/file",
    tag = "Slides",
    security(("bearer_auth" = [])),
    params(
        ("id" = String, Path, description = "Carousel ID"),
        ("slide_id" = String, Path, description = "Slide ID")
    ),
    request_body(content = String, content_type = "multipart/form-data", description = "Multipart upload with `file` or `slide` image field"),
    responses(
        (status = 200, description = "Slide image replaced preserving position and alt_text", body = CarouselDetailDto),
        (status = 400, description = "Invalid image payload"),
        (status = 404, description = "Slide not found")
    )
)]
pub async fn replace_slide_file(
    State(state): State<AppState>,
    principal: Principal,
    Path((id, slide_id)): Path<(String, String)>,
    mut multipart: Multipart,
) -> Result<Json<CarouselDetailDto>, AppError> {
    principal.require_scope(ApiScope::CarouselsWrite)?;

    let existing: Option<(String, String)> = sqlx::query_as(
        "SELECT storage_key, filename FROM carousel_slides WHERE id = ? AND carousel_id = ?",
    )
    .bind(&slide_id)
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?;

    let (old_storage_key, old_filename) =
        existing.ok_or_else(|| AppError::NotFound("Slide not found".to_string()))?;

    let mut replacement: Option<(String, Vec<u8>)> = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Failed to read multipart field: {e}")))?
    {
        let name = field.name().unwrap_or("").to_string();
        if matches!(name.as_str(), "file" | "slide" | "slides") {
            let fallback = old_filename.clone();
            let filename = sanitize_filename(field.file_name(), &fallback);
            let data = field
                .bytes()
                .await
                .map_err(|e| AppError::BadRequest(format!("Failed reading slide bytes: {e}")))?
                .to_vec();
            replacement = Some((filename, data));
            break;
        }
    }

    let (new_filename, bytes) = replacement.ok_or_else(|| {
        AppError::BadRequest("Multipart field 'file' or 'slide' is required".to_string())
    })?;
    let meta = validate_image_bytes(&bytes, state.config.max_slide_bytes)?;

    let new_object_id = Uuid::now_v7().to_string();
    let new_storage_key = format!("carousels/{id}/{new_object_id}.{}", meta.ext);
    state
        .storage
        .put_object(&new_storage_key, bytes, meta.mime_type)
        .await?;

    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let mut tx = state.pool.begin().await?;
    let update_res = sqlx::query(
        "UPDATE carousel_slides SET storage_key = ?, filename = ?, mime_type = ?, \
         size_bytes = ?, width = ?, height = ? WHERE id = ? AND carousel_id = ?",
    )
    .bind(&new_storage_key)
    .bind(&new_filename)
    .bind(meta.mime_type)
    .bind(meta.size_bytes)
    .bind(meta.width)
    .bind(meta.height)
    .bind(&slide_id)
    .bind(&id)
    .execute(&mut *tx)
    .await;

    if let Err(err) = update_res {
        let _ = state.storage.delete_object(&new_storage_key).await;
        return Err(err.into());
    }

    sqlx::query("UPDATE carousels SET updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(&id)
        .execute(&mut *tx)
        .await?;

    record_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        "slide_replaced",
        json!({
            "slide_id": slide_id,
            "previous_filename": old_filename,
            "filename": new_filename,
            "mime_type": meta.mime_type
        }),
    )
    .await?;

    tx.commit().await?;

    if old_storage_key != new_storage_key {
        let _ = state.storage.delete_object(&old_storage_key).await;
    }

    Ok(Json(fetch_carousel_detail(&state, &id).await?))
}

#[utoipa::path(
    put,
    path = "/api/v1/carousels/{id}/slides/reorder",
    tag = "Slides",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Carousel ID")),
    request_body = ReorderSlidesRequest,
    responses(
        (status = 200, description = "Slides reordered", body = CarouselDetailDto),
        (status = 400, description = "slide_ids must contain every slide ID exactly once"),
        (status = 404, description = "Carousel not found")
    )
)]
pub async fn reorder_slides(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    Json(payload): Json<ReorderSlidesRequest>,
) -> Result<Json<CarouselDetailDto>, AppError> {
    principal.require_scope(ApiScope::CarouselsWrite)?;

    let existing_rows: Vec<(String,)> = sqlx::query_as(
        "SELECT id FROM carousel_slides WHERE carousel_id = ? ORDER BY position ASC",
    )
    .bind(&id)
    .fetch_all(&state.pool)
    .await?;

    if existing_rows.is_empty() {
        let exists: Option<(String,)> = sqlx::query_as("SELECT id FROM carousels WHERE id = ?")
            .bind(&id)
            .fetch_optional(&state.pool)
            .await?;
        if exists.is_none() {
            return Err(AppError::NotFound("Carousel not found".to_string()));
        }
    }

    let existing_set: HashSet<String> = existing_rows.into_iter().map(|(s,)| s).collect();
    let incoming_set: HashSet<String> = payload.slide_ids.iter().cloned().collect();

    if existing_set.len() != payload.slide_ids.len() || existing_set != incoming_set {
        return Err(AppError::BadRequest(
            "slide_ids must be an exact permutation of the carousel's current slide IDs"
                .to_string(),
        ));
    }

    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let mut tx = state.pool.begin().await?;
    for (idx, slide_id) in payload.slide_ids.iter().enumerate() {
        sqlx::query("UPDATE carousel_slides SET position = ? WHERE id = ? AND carousel_id = ?")
            .bind(idx as i64)
            .bind(slide_id)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
    }

    sqlx::query("UPDATE carousels SET updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(&id)
        .execute(&mut *tx)
        .await?;

    record_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        "slides_reordered",
        json!({ "count": payload.slide_ids.len() }),
    )
    .await?;

    tx.commit().await?;

    Ok(Json(fetch_carousel_detail(&state, &id).await?))
}

#[utoipa::path(
    delete,
    path = "/api/v1/carousels/{id}/slides/{slide_id}",
    tag = "Slides",
    security(("bearer_auth" = [])),
    params(
        ("id" = String, Path, description = "Carousel ID"),
        ("slide_id" = String, Path, description = "Slide ID")
    ),
    responses(
        (status = 200, description = "Slide deleted and positions compacted", body = CarouselDetailDto),
        (status = 404, description = "Slide not found")
    )
)]
pub async fn delete_slide(
    State(state): State<AppState>,
    principal: Principal,
    Path((id, slide_id)): Path<(String, String)>,
) -> Result<Json<CarouselDetailDto>, AppError> {
    principal.require_scope(ApiScope::CarouselsWrite)?;

    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT storage_key, filename FROM carousel_slides WHERE id = ? AND carousel_id = ?",
    )
    .bind(&slide_id)
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?;

    let (storage_key, filename) =
        row.ok_or_else(|| AppError::NotFound("Slide not found".to_string()))?;

    state.storage.delete_object(&storage_key).await?;

    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let mut tx = state.pool.begin().await?;
    sqlx::query("DELETE FROM carousel_slides WHERE id = ? AND carousel_id = ?")
        .bind(&slide_id)
        .bind(&id)
        .execute(&mut *tx)
        .await?;

    let remaining: Vec<(String,)> = sqlx::query_as(
        "SELECT id FROM carousel_slides WHERE carousel_id = ? ORDER BY position ASC",
    )
    .bind(&id)
    .fetch_all(&mut *tx)
    .await?;

    for (idx, (rem_id,)) in remaining.iter().enumerate() {
        sqlx::query("UPDATE carousel_slides SET position = ? WHERE id = ?")
            .bind(idx as i64)
            .bind(rem_id)
            .execute(&mut *tx)
            .await?;
    }

    sqlx::query("UPDATE carousels SET updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(&id)
        .execute(&mut *tx)
        .await?;

    record_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        "slide_deleted",
        json!({ "filename": filename, "slide_id": slide_id }),
    )
    .await?;

    tx.commit().await?;

    Ok(Json(fetch_carousel_detail(&state, &id).await?))
}

#[utoipa::path(
    post,
    path = "/api/v1/carousels/claim-next",
    tag = "Publishing",
    security(("bearer_auth" = [])),
    request_body(content = Option<ClaimNextRequest>, description = "Optional lease options"),
    responses(
        (status = 200, description = "Carousel claimed and locked for publishing", body = CarouselDetailDto),
        (status = 204, description = "No eligible ready carousel available")
    )
)]
pub async fn claim_next_carousel(
    State(state): State<AppState>,
    principal: Principal,
    body: Option<Json<ClaimNextRequest>>,
) -> Result<Response, AppError> {
    principal.require_scope(ApiScope::CarouselsPublish)?;

    let opts = body.map(|Json(b)| b).unwrap_or_default();
    let lease_secs = opts
        .lease_seconds
        .unwrap_or(state.config.claim_lease_seconds)
        .clamp(60, 7200);
    let only_due = opts.only_due.unwrap_or(true);

    let now_dt = Utc::now();
    let now = now_dt.to_rfc3339();
    let locked_until = (now_dt + Duration::seconds(lease_secs)).to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let mut tx = state.pool.begin_with("BEGIN IMMEDIATE").await?;

    let pick_result: Option<(String,)> = if only_due {
        sqlx::query_as(
            "SELECT id FROM carousels \
             WHERE (status = 'ready' OR (status = 'publishing' AND locked_until <= ?)) \
               AND (scheduled_at IS NULL OR scheduled_at <= ?) \
             ORDER BY COALESCE(scheduled_at, created_at) ASC LIMIT 1",
        )
        .bind(&now)
        .bind(&now)
        .fetch_optional(&mut *tx)
        .await?
    } else {
        sqlx::query_as(
            "SELECT id FROM carousels \
             WHERE (status = 'ready' OR (status = 'publishing' AND locked_until <= ?)) \
             ORDER BY COALESCE(scheduled_at, created_at) ASC LIMIT 1",
        )
        .bind(&now)
        .fetch_optional(&mut *tx)
        .await?
    };

    let Some((carousel_id,)) = pick_result else {
        tx.commit().await?;
        return Ok(StatusCode::NO_CONTENT.into_response());
    };

    sqlx::query(
        "UPDATE carousels SET status = 'publishing', locked_by = ?, locked_until = ?, updated_at = ? \
         WHERE id = ? AND (status = 'ready' OR (status = 'publishing' AND locked_until <= ?))",
    )
    .bind(&actor_label)
    .bind(&locked_until)
    .bind(&now)
    .bind(&carousel_id)
    .bind(&now)
    .execute(&mut *tx)
    .await?;

    record_activity(
        &mut *tx,
        &carousel_id,
        actor_type,
        &actor_id,
        &actor_label,
        "claimed",
        json!({ "locked_until": locked_until, "lease_seconds": lease_secs }),
    )
    .await?;

    tx.commit().await?;

    let detail = fetch_carousel_detail(&state, &carousel_id).await?;
    Ok((StatusCode::OK, Json(detail)).into_response())
}

#[utoipa::path(
    post,
    path = "/api/v1/carousels/{id}/claim",
    tag = "Publishing",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Carousel ID")),
    request_body(content = Option<ClaimRequest>, description = "Optional lease duration"),
    responses(
        (status = 200, description = "Carousel claimed", body = CarouselDetailDto),
        (status = 404, description = "Not found"),
        (status = 409, description = "Carousel is not ready or currently locked")
    )
)]
pub async fn claim_carousel(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    body: Option<Json<ClaimRequest>>,
) -> Result<Json<CarouselDetailDto>, AppError> {
    principal.require_scope(ApiScope::CarouselsPublish)?;

    let exists: Option<(String, Option<String>)> =
        sqlx::query_as("SELECT status, locked_by FROM carousels WHERE id = ?")
            .bind(&id)
            .fetch_optional(&state.pool)
            .await?;

    let (current_status, current_locked_by) =
        exists.ok_or_else(|| AppError::NotFound("Carousel not found".to_string()))?;

    let lease_secs = body
        .and_then(|Json(b)| b.lease_seconds)
        .unwrap_or(state.config.claim_lease_seconds)
        .clamp(60, 7200);

    let now_dt = Utc::now();
    let now = now_dt.to_rfc3339();
    let locked_until = (now_dt + Duration::seconds(lease_secs)).to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let mut tx = state.pool.begin().await?;
    let res = sqlx::query(
        "UPDATE carousels SET status = 'publishing', locked_by = ?, locked_until = ?, updated_at = ? \
         WHERE id = ? AND (status = 'ready' OR (status = 'publishing' AND locked_until <= ?))",
    )
    .bind(&actor_label)
    .bind(&locked_until)
    .bind(&now)
    .bind(&id)
    .bind(&now)
    .execute(&mut *tx)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::Conflict(format!(
            "Carousel cannot be claimed (current status: '{current_status}', locked_by: {})",
            current_locked_by.unwrap_or_else(|| "none".to_string())
        )));
    }

    record_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        "claimed",
        json!({ "locked_until": locked_until, "lease_seconds": lease_secs }),
    )
    .await?;

    tx.commit().await?;

    Ok(Json(fetch_carousel_detail(&state, &id).await?))
}

#[utoipa::path(
    post,
    path = "/api/v1/carousels/{id}/published",
    tag = "Publishing",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Carousel ID")),
    request_body = ReportPublishedRequest,
    responses(
        (status = 200, description = "Marked as published", body = CarouselDetailDto),
        (status = 404, description = "Not found")
    )
)]
pub async fn mark_published(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    Json(payload): Json<ReportPublishedRequest>,
) -> Result<Json<CarouselDetailDto>, AppError> {
    principal.require_scope(ApiScope::CarouselsPublish)?;

    let ig_post_id = payload.ig_post_id.trim();
    if ig_post_id.is_empty() {
        return Err(AppError::BadRequest("ig_post_id is required".to_string()));
    }
    let ig_permalink = payload
        .ig_permalink
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let mut tx = state.pool.begin().await?;
    let res = sqlx::query(
        "UPDATE carousels SET status = 'published', ig_post_id = ?, ig_permalink = ?, \
         locked_by = NULL, locked_until = NULL, last_error = NULL, published_at = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(ig_post_id)
    .bind(&ig_permalink)
    .bind(&now)
    .bind(&now)
    .bind(&id)
    .execute(&mut *tx)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Carousel not found".to_string()));
    }

    record_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        "published",
        json!({ "ig_post_id": ig_post_id, "ig_permalink": ig_permalink }),
    )
    .await?;

    tx.commit().await?;

    Ok(Json(fetch_carousel_detail(&state, &id).await?))
}

#[utoipa::path(
    post,
    path = "/api/v1/carousels/{id}/failed",
    tag = "Publishing",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Carousel ID")),
    request_body = ReportFailedRequest,
    responses(
        (status = 200, description = "Marked as failed", body = CarouselDetailDto),
        (status = 404, description = "Not found")
    )
)]
pub async fn mark_failed(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    Json(payload): Json<ReportFailedRequest>,
) -> Result<Json<CarouselDetailDto>, AppError> {
    principal.require_scope(ApiScope::CarouselsPublish)?;

    let err_msg = payload.error.trim();
    if err_msg.is_empty() {
        return Err(AppError::BadRequest(
            "error message is required".to_string(),
        ));
    }

    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let mut tx = state.pool.begin().await?;
    let res = sqlx::query(
        "UPDATE carousels SET status = 'failed', last_error = ?, locked_by = NULL, locked_until = NULL, \
         updated_at = ? WHERE id = ?",
    )
    .bind(err_msg)
    .bind(&now)
    .bind(&id)
    .execute(&mut *tx)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Carousel not found".to_string()));
    }

    record_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        "failed",
        json!({ "error": err_msg }),
    )
    .await?;

    tx.commit().await?;

    Ok(Json(fetch_carousel_detail(&state, &id).await?))
}

#[utoipa::path(
    post,
    path = "/api/v1/carousels/{id}/release",
    tag = "Publishing",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Carousel ID")),
    responses(
        (status = 200, description = "Lock released back to ready", body = CarouselDetailDto),
        (status = 404, description = "Not found"),
        (status = 409, description = "Carousel is not currently publishing")
    )
)]
pub async fn release_carousel(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<CarouselDetailDto>, AppError> {
    principal.require_scope(ApiScope::CarouselsPublish)?;

    let exists: Option<(String,)> = sqlx::query_as("SELECT status FROM carousels WHERE id = ?")
        .bind(&id)
        .fetch_optional(&state.pool)
        .await?;
    let (status,) = exists.ok_or_else(|| AppError::NotFound("Carousel not found".to_string()))?;
    if status != "publishing" {
        return Err(AppError::Conflict(format!(
            "Only publishing carousels can be released (current status: '{status}')"
        )));
    }

    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE carousels SET status = 'ready', locked_by = NULL, locked_until = NULL, updated_at = ? \
         WHERE id = ?",
    )
    .bind(&now)
    .bind(&id)
    .execute(&mut *tx)
    .await?;

    record_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        "released",
        json!({ "to": "ready" }),
    )
    .await?;

    tx.commit().await?;

    Ok(Json(fetch_carousel_detail(&state, &id).await?))
}

#[utoipa::path(
    post,
    path = "/api/v1/carousels/{id}/unlock",
    tag = "Publishing",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Carousel ID")),
    responses(
        (status = 200, description = "Force-unlocked/reset to ready", body = CarouselDetailDto),
        (status = 403, description = "Admin only"),
        (status = 404, description = "Not found")
    )
)]
pub async fn unlock_carousel(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<CarouselDetailDto>, AppError> {
    principal.require_admin()?;

    let existing: Option<(String, Option<String>)> =
        sqlx::query_as("SELECT status, locked_by FROM carousels WHERE id = ?")
            .bind(&id)
            .fetch_optional(&state.pool)
            .await?;

    let (old_status, old_locked_by) =
        existing.ok_or_else(|| AppError::NotFound("Carousel not found".to_string()))?;

    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE carousels SET status = 'ready', locked_by = NULL, locked_until = NULL, \
         last_error = NULL, updated_at = ? WHERE id = ?",
    )
    .bind(&now)
    .bind(&id)
    .execute(&mut *tx)
    .await?;

    record_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        "unlocked",
        json!({ "from": old_status, "previous_locked_by": old_locked_by, "to": "ready" }),
    )
    .await?;

    tx.commit().await?;

    Ok(Json(fetch_carousel_detail(&state, &id).await?))
}
