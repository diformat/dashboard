use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use serde_json::json;
use sqlx::{QueryBuilder, Sqlite};
use uuid::Uuid;

use crate::{
    auth::Principal,
    db::record_activity,
    error::AppError,
    models::{
        AnonymizationReport, ApiScope, CarouselDetailDto, CreateResearchIdeaRequest, IdeaStatus,
        IdeaType, ListResearchQuery, PermissionGateType, PermissionStatus, ResearchIdeaDto,
        ResearchListResponse, UpdateResearchIdeaRequest,
    },
    routes::{
        carousels::fetch_carousel_detail_pub,
        permissions::{auto_resolve_pending_permissions, upsert_pending_permission},
    },
    AppState,
};

#[derive(sqlx::FromRow)]
struct ResearchIdeaRow {
    id: String,
    source_type: String,
    source_order_id: Option<String>,
    idea_type: String,
    title: String,
    hook: String,
    angle: String,
    outline_points: String,
    target_category: Option<String>,
    tags: String,
    status: String,
    promoted_carousel_id: Option<String>,
    anonymization_report: Option<String>,
    created_by: String,
    created_at: String,
    updated_at: String,
}

fn row_to_dto(row: ResearchIdeaRow) -> ResearchIdeaDto {
    let outline_points: Vec<String> = serde_json::from_str(&row.outline_points).unwrap_or_default();
    let tags: Vec<String> = serde_json::from_str(&row.tags).unwrap_or_default();
    let anonymization_report: Option<AnonymizationReport> = row
        .anonymization_report
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());
    ResearchIdeaDto {
        id: row.id,
        source_type: row.source_type,
        source_order_id: row.source_order_id,
        idea_type: IdeaType::from_db(&row.idea_type),
        title: row.title,
        hook: row.hook,
        angle: row.angle,
        outline_points,
        target_category: row.target_category,
        tags,
        status: IdeaStatus::from_db(&row.status),
        promoted_carousel_id: row.promoted_carousel_id,
        anonymization_report,
        created_by: row.created_by,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

pub async fn fetch_research_idea(state: &AppState, id: &str) -> Result<ResearchIdeaDto, AppError> {
    let row: ResearchIdeaRow = sqlx::query_as(
        "SELECT id, source_type, source_order_id, idea_type, title, hook, angle, outline_points, \
         target_category, tags, status, promoted_carousel_id, anonymization_report, \
         created_by, created_at, updated_at FROM research_ideas WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Research idea not found".to_string()))?;
    Ok(row_to_dto(row))
}

#[utoipa::path(
    get,
    path = "/api/v1/research",
    tag = "Research & Ide",
    security(("bearer_auth" = [])),
    params(ListResearchQuery),
    responses(
        (status = 200, description = "List of research ideas", body = ResearchListResponse)
    )
)]
pub async fn list_research_ideas(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<ListResearchQuery>,
) -> Result<Json<ResearchListResponse>, AppError> {
    principal.require_scope(ApiScope::ResearchRead)?;

    let status = query
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
        .map(str::to_lowercase);
    let idea_type = query
        .idea_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
        .map(str::to_lowercase);
    let search = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s.to_lowercase()));

    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
        "SELECT id, source_type, source_order_id, idea_type, title, hook, angle, outline_points, \
         target_category, tags, status, promoted_carousel_id, anonymization_report, \
         created_by, created_at, updated_at FROM research_ideas WHERE 1=1",
    );

    if let Some(ref st) = status {
        qb.push(" AND status = ").push_bind(st.clone());
    }
    if let Some(ref it) = idea_type {
        qb.push(" AND idea_type = ").push_bind(it.clone());
    }
    if let Some(ref pat) = search {
        qb.push(" AND (LOWER(title) LIKE ")
            .push_bind(pat.clone())
            .push(" OR LOWER(hook) LIKE ")
            .push_bind(pat.clone())
            .push(" OR LOWER(angle) LIKE ")
            .push_bind(pat.clone())
            .push(")");
    }
    qb.push(" ORDER BY created_at DESC LIMIT 200");

    let rows: Vec<ResearchIdeaRow> = qb.build_query_as().fetch_all(&state.pool).await?;
    let total = rows.len() as i64;
    let items = rows.into_iter().map(row_to_dto).collect();

    Ok(Json(ResearchListResponse { items, total }))
}

#[utoipa::path(
    post,
    path = "/api/v1/research",
    tag = "Research & Ide",
    security(("bearer_auth" = [])),
    request_body = CreateResearchIdeaRequest,
    responses(
        (status = 201, description = "Research idea created and queued in Inbox Permission", body = ResearchIdeaDto)
    )
)]
pub async fn create_research_idea(
    State(state): State<AppState>,
    principal: Principal,
    Json(payload): Json<CreateResearchIdeaRequest>,
) -> Result<(StatusCode, Json<ResearchIdeaDto>), AppError> {
    principal.require_scope(ApiScope::ResearchWrite)?;

    let title = payload.title.trim();
    if title.is_empty() {
        return Err(AppError::BadRequest("title is required".to_string()));
    }

    let id = Uuid::now_v7().to_string();
    let now = Utc::now().to_rfc3339();
    let (_, _, actor_label) = principal.actor_tuple();
    let source_type = payload
        .source_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("manual");

    let outline_json =
        serde_json::to_string(&payload.outline_points).unwrap_or_else(|_| "[]".to_string());
    let tags_json = serde_json::to_string(&payload.tags).unwrap_or_else(|_| "[]".to_string());
    let category = payload
        .target_category
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO research_ideas \
         (id, source_type, idea_type, title, hook, angle, outline_points, target_category, tags, status, created_by, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'pending', ?, ?, ?)",
    )
    .bind(&id)
    .bind(source_type)
    .bind(payload.idea_type.as_str())
    .bind(title)
    .bind(payload.hook.trim())
    .bind(payload.angle.trim())
    .bind(&outline_json)
    .bind(&category)
    .bind(&tags_json)
    .bind(&actor_label)
    .bind(&now)
    .bind(&now)
    .execute(&mut *tx)
    .await?;

    let perm_title = format!("Ide Riset: {title}");
    let perm_summary = format!(
        "Kartu ide {} ({}) menunggu approval Eksekutif.",
        payload.idea_type.as_str(),
        source_type
    );
    let perm_payload = json!({
        "idea_type": payload.idea_type.as_str(),
        "source_type": source_type,
        "hook": payload.hook.trim(),
        "angle": payload.angle.trim(),
        "outline_points": payload.outline_points
    });

    upsert_pending_permission(
        &mut tx,
        PermissionGateType::ResearchIdea,
        "research_idea",
        &id,
        &perm_title,
        &perm_summary,
        perm_payload.clone(),
        &actor_label,
    )
    .await?;

    tx.commit().await?;

    crate::telegram::spawn_notify_permission(
        state.clone(),
        PermissionGateType::ResearchIdea,
        "research_idea".to_string(),
        id.clone(),
        perm_title,
        perm_summary,
        perm_payload,
        actor_label,
    );

    Ok((
        StatusCode::CREATED,
        Json(fetch_research_idea(&state, &id).await?),
    ))
}

#[utoipa::path(
    patch,
    path = "/api/v1/research/{id}",
    tag = "Research & Ide",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Research idea ID")),
    request_body = UpdateResearchIdeaRequest,
    responses(
        (status = 200, description = "Research idea updated", body = ResearchIdeaDto),
        (status = 404, description = "Not found")
    )
)]
pub async fn update_research_idea(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    Json(payload): Json<UpdateResearchIdeaRequest>,
) -> Result<Json<ResearchIdeaDto>, AppError> {
    principal.require_scope(ApiScope::ResearchWrite)?;

    let existing: ResearchIdeaRow = sqlx::query_as(
        "SELECT id, source_type, source_order_id, idea_type, title, hook, angle, outline_points, \
         target_category, tags, status, promoted_carousel_id, anonymization_report, \
         created_by, created_at, updated_at FROM research_ideas WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Research idea not found".to_string()))?;

    let idea_type = payload
        .idea_type
        .map(|t| t.as_str().to_string())
        .unwrap_or(existing.idea_type);
    let title = payload.title.unwrap_or(existing.title);
    let hook = payload.hook.unwrap_or(existing.hook);
    let angle = payload.angle.unwrap_or(existing.angle);
    let outline_points = payload
        .outline_points
        .map(|v| serde_json::to_string(&v).unwrap_or_else(|_| "[]".to_string()))
        .unwrap_or(existing.outline_points);
    let target_category = match payload.target_category {
        Some(opt) => opt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        None => existing.target_category,
    };
    let tags = payload
        .tags
        .map(|v| serde_json::to_string(&v).unwrap_or_else(|_| "[]".to_string()))
        .unwrap_or(existing.tags);
    let old_status = existing.status;
    let new_status = payload
        .status
        .map(|s| s.as_str().to_string())
        .unwrap_or_else(|| old_status.clone());
    if old_status != new_status && matches!(new_status.as_str(), "approved" | "rejected") {
        principal.require_admin()?;
    }
    let now = Utc::now().to_rfc3339();
    let (_, _, actor_label) = principal.actor_tuple();

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE research_ideas SET idea_type = ?, title = ?, hook = ?, angle = ?, outline_points = ?, \
         target_category = ?, tags = ?, status = ?, updated_at = ? WHERE id = ?",
    )
    .bind(&idea_type)
    .bind(&title)
    .bind(&hook)
    .bind(&angle)
    .bind(&outline_points)
    .bind(&target_category)
    .bind(&tags)
    .bind(&new_status)
    .bind(&now)
    .bind(&id)
    .execute(&mut *tx)
    .await?;

    if old_status == "pending" && new_status == "approved" {
        auto_resolve_pending_permissions(
            &mut *tx,
            "research_idea",
            &id,
            PermissionGateType::ResearchIdea,
            PermissionStatus::Approved,
            &actor_label,
            Some("Approved directly from Research & Ide"),
        )
        .await?;
    } else if old_status == "pending" && new_status == "rejected" {
        auto_resolve_pending_permissions(
            &mut *tx,
            "research_idea",
            &id,
            PermissionGateType::ResearchIdea,
            PermissionStatus::Rejected,
            &actor_label,
            Some("Rejected directly from Research & Ide"),
        )
        .await?;
    }

    tx.commit().await?;

    Ok(Json(fetch_research_idea(&state, &id).await?))
}

#[utoipa::path(
    delete,
    path = "/api/v1/research/{id}",
    tag = "Research & Ide",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Research idea ID")),
    responses(
        (status = 204, description = "Research idea deleted"),
        (status = 404, description = "Not found")
    )
)]
pub async fn delete_research_idea(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    principal.require_scope(ApiScope::ResearchWrite)?;

    let res = sqlx::query("DELETE FROM research_ideas WHERE id = ?")
        .bind(&id)
        .execute(&state.pool)
        .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Research idea not found".to_string()));
    }
    sqlx::query(
        "DELETE FROM permission_requests WHERE entity_type = 'research_idea' AND entity_id = ?",
    )
    .bind(&id)
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/api/v1/research/{id}/promote",
    tag = "Research & Ide",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Research idea ID")),
    responses(
        (status = 201, description = "Idea promoted to draft carousel", body = CarouselDetailDto),
        (status = 409, description = "Idea must be approved or not yet promoted")
    )
)]
pub async fn promote_research_idea(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<CarouselDetailDto>), AppError> {
    principal.require_scope(ApiScope::ResearchWrite)?;
    principal.require_scope(ApiScope::CarouselsWrite)?;

    let idea = fetch_research_idea(&state, &id).await?;
    if let Some(ref cid) = idea.promoted_carousel_id {
        let existing = fetch_carousel_detail_pub(&state, cid).await?;
        return Ok((StatusCode::OK, Json(existing)));
    }
    if idea.status == IdeaStatus::Rejected {
        return Err(AppError::Conflict(
            "Rejected ideas cannot be promoted to carousels".to_string(),
        ));
    }
    if idea.status == IdeaStatus::Pending {
        principal.require_admin()?;
    }

    let carousel_id = Uuid::now_v7().to_string();
    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let mut caption_parts = Vec::new();
    if !idea.hook.trim().is_empty() {
        caption_parts.push(idea.hook.trim().to_string());
    }
    if !idea.angle.trim().is_empty() {
        caption_parts.push(idea.angle.trim().to_string());
    }
    let caption = caption_parts.join("\n\n");

    let hashtags: Vec<String> = idea
        .tags
        .iter()
        .map(|t| {
            let clean = t.trim().trim_start_matches('#');
            format!("#{clean}")
        })
        .collect();
    let hashtags_json = serde_json::to_string(&hashtags).unwrap_or_else(|_| "[]".to_string());
    let tags_json = serde_json::to_string(&idea.tags).unwrap_or_else(|_| "[]".to_string());
    let notes = format!(
        "Dipromosikan dari Research & Ide ({}) — Poin slide:\n{}",
        idea.source_type,
        idea.outline_points
            .iter()
            .enumerate()
            .map(|(i, p)| format!("{}. {}", i + 1, p))
            .collect::<Vec<_>>()
            .join("\n")
    );

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO carousels (id, title, caption, hashtags, category, tags, notes, aspect_ratio, status, created_by, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, '4:5', 'draft', ?, ?, ?)",
    )
    .bind(&carousel_id)
    .bind(&idea.title)
    .bind(&caption)
    .bind(&hashtags_json)
    .bind(&idea.target_category)
    .bind(&tags_json)
    .bind(&notes)
    .bind(&actor_label)
    .bind(&now)
    .bind(&now)
    .execute(&mut *tx)
    .await?;

    record_activity(
        &mut *tx,
        &carousel_id,
        actor_type,
        &actor_id,
        &actor_label,
        "created",
        json!({ "status": "draft", "source_research_idea_id": id }),
    )
    .await?;

    sqlx::query(
        "UPDATE research_ideas SET status = 'promoted', promoted_carousel_id = ?, updated_at = ? WHERE id = ?",
    )
    .bind(&carousel_id)
    .bind(&now)
    .bind(&id)
    .execute(&mut *tx)
    .await?;

    auto_resolve_pending_permissions(
        &mut *tx,
        "research_idea",
        &id,
        PermissionGateType::ResearchIdea,
        PermissionStatus::Approved,
        &actor_label,
        Some("Approved & promoted to draft carousel"),
    )
    .await?;

    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(fetch_carousel_detail_pub(&state, &carousel_id).await?),
    ))
}
