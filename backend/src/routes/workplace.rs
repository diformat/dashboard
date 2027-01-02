use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use uuid::Uuid;

use crate::{
    auth::Principal,
    error::AppError,
    models::{
        ApiScope, CreateWorkplaceNoteRequest, ListWorkplaceNotesQuery, UpdateWorkplaceNoteRequest,
        WorkplaceNoteDto, WorkplaceNoteListResponse,
    },
    AppState,
};

pub const MAX_BOARD_SLOTS: i64 = 8;
pub const MAX_NOTE_CHARS: usize = 240;
const MAX_AUTHOR_LABEL_CHARS: usize = 48;

#[derive(sqlx::FromRow)]
struct WorkplaceNoteRow {
    id: String,
    content: String,
    author_role: String,
    author_label: String,
    color: String,
    pinned: i64,
    created_by_type: String,
    created_by_id: String,
    created_at: String,
    updated_at: String,
}

fn row_to_dto(row: WorkplaceNoteRow) -> WorkplaceNoteDto {
    WorkplaceNoteDto {
        id: row.id,
        content: row.content,
        author_role: row.author_role,
        author_label: row.author_label,
        color: row.color,
        pinned: row.pinned != 0,
        created_by_type: row.created_by_type,
        created_by_id: row.created_by_id,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

fn validate_role(raw: &str) -> Result<String, AppError> {
    let normalized = raw.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "executive" | "workers" | "qa" | "scout" | "designer" | "researcher" | "marketing" => {
            Ok(normalized)
        }
        other => Err(AppError::BadRequest(format!(
            "Invalid author_role '{other}': expected executive, workers, qa, scout, designer, researcher, or marketing"
        ))),
    }
}

fn infer_role(principal: &Principal) -> String {
    match principal {
        Principal::Admin { .. } => "executive".to_string(),
        Principal::ApiKey { scopes, .. } => {
            if scopes.contains(&ApiScope::OrdersRead) || scopes.contains(&ApiScope::OrdersWrite) {
                "workers".to_string()
            } else if scopes.contains(&ApiScope::ScoutRead)
                || scopes.contains(&ApiScope::ScoutWrite)
            {
                "scout".to_string()
            } else if scopes.contains(&ApiScope::CarouselsRead)
                || scopes.contains(&ApiScope::CarouselsWrite)
                || scopes.contains(&ApiScope::CarouselsPublish)
            {
                "designer".to_string()
            } else if scopes.contains(&ApiScope::ResearchRead)
                || scopes.contains(&ApiScope::ResearchWrite)
            {
                "researcher".to_string()
            } else if scopes.contains(&ApiScope::MarketingRead)
                || scopes.contains(&ApiScope::MarketingWrite)
            {
                "marketing".to_string()
            } else {
                "workers".to_string()
            }
        }
    }
}

fn validate_color(raw: &str) -> Result<String, AppError> {
    let normalized = raw.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "yellow" | "blue" | "teal" | "green" | "purple" | "rose" => Ok(normalized),
        other => Err(AppError::BadRequest(format!(
            "Invalid color '{other}': expected yellow, blue, teal, green, purple, or rose"
        ))),
    }
}

fn validate_content(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::BadRequest(
            "Catatan tidak boleh kosong".to_string(),
        ));
    }
    if trimmed.chars().count() > MAX_NOTE_CHARS {
        return Err(AppError::BadRequest(format!(
            "Catatan maksimal {MAX_NOTE_CHARS} karakter agar pas di Note Board"
        )));
    }
    Ok(trimmed.to_string())
}

fn validate_author_label(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::BadRequest(
            "Label penulis tidak boleh kosong".to_string(),
        ));
    }
    Ok(trimmed.chars().take(MAX_AUTHOR_LABEL_CHARS).collect())
}

fn can_modify(principal: &Principal, row: &WorkplaceNoteRow) -> bool {
    if matches!(principal, Principal::Admin { .. }) {
        return true;
    }
    let (actor_type, actor_id, _) = principal.actor_tuple();
    row.created_by_type == actor_type && row.created_by_id == actor_id
}

#[utoipa::path(
    get,
    path = "/api/v1/workplace/notes",
    tag = "Workplace",
    security(("bearer_auth" = [])),
    params(ListWorkplaceNotesQuery),
    responses(
        (status = 200, description = "Pinned notes visible to Executive and all divisions/roles", body = WorkplaceNoteListResponse),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn list_workplace_notes(
    State(state): State<AppState>,
    _principal: Principal,
    Query(query): Query<ListWorkplaceNotesQuery>,
) -> Result<Json<WorkplaceNoteListResponse>, AppError> {
    let include_unpinned = query.include_unpinned.unwrap_or(false);
    let limit = query.limit.unwrap_or(MAX_BOARD_SLOTS).clamp(1, 20);

    let (total,): (i64,) = if include_unpinned {
        sqlx::query_as("SELECT COUNT(*) FROM workplace_notes")
            .fetch_one(&state.pool)
            .await?
    } else {
        sqlx::query_as("SELECT COUNT(*) FROM workplace_notes WHERE pinned = 1")
            .fetch_one(&state.pool)
            .await?
    };

    let rows: Vec<WorkplaceNoteRow> = if include_unpinned {
        sqlx::query_as(
            "SELECT id, content, author_role, author_label, color, pinned, created_by_type, created_by_id, created_at, updated_at \
             FROM workplace_notes ORDER BY pinned DESC, created_at DESC LIMIT ?",
        )
        .bind(limit)
        .fetch_all(&state.pool)
        .await?
    } else {
        sqlx::query_as(
            "SELECT id, content, author_role, author_label, color, pinned, created_by_type, created_by_id, created_at, updated_at \
             FROM workplace_notes WHERE pinned = 1 ORDER BY created_at DESC LIMIT ?",
        )
        .bind(limit)
        .fetch_all(&state.pool)
        .await?
    };

    Ok(Json(WorkplaceNoteListResponse {
        items: rows.into_iter().map(row_to_dto).collect(),
        total,
        max_board_slots: MAX_BOARD_SLOTS,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/workplace/notes",
    tag = "Workplace",
    security(("bearer_auth" = [])),
    request_body = CreateWorkplaceNoteRequest,
    responses(
        (status = 201, description = "Note pinned to Workplace Note Board", body = WorkplaceNoteDto),
        (status = 400, description = "Validation error"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn create_workplace_note(
    State(state): State<AppState>,
    principal: Principal,
    Json(payload): Json<CreateWorkplaceNoteRequest>,
) -> Result<(StatusCode, Json<WorkplaceNoteDto>), AppError> {
    let content = validate_content(&payload.content)?;
    let author_role = match payload.author_role.as_deref() {
        Some(r) if !r.trim().is_empty() => validate_role(r)?,
        _ => infer_role(&principal),
    };
    if matches!(principal, Principal::ApiKey { .. }) && author_role == "executive" {
        return Err(AppError::Forbidden(
            "API key tidak dapat menggunakan role 'executive'".to_string(),
        ));
    }
    let default_label = match &principal {
        Principal::Admin { .. } => "Executive".to_string(),
        Principal::ApiKey { name, .. } => name.chars().take(MAX_AUTHOR_LABEL_CHARS).collect(),
    };
    let author_label = match payload.author_label.as_deref() {
        Some(l) if !l.trim().is_empty() => validate_author_label(l)?,
        _ => default_label,
    };
    let color = match payload.color.as_deref() {
        Some(c) if !c.trim().is_empty() => validate_color(c)?,
        _ => "yellow".to_string(),
    };

    let (actor_type, actor_id, _) = principal.actor_tuple();
    let id = Uuid::now_v7().to_string();
    let now = Utc::now().to_rfc3339();

    sqlx::query(
        "INSERT INTO workplace_notes \
         (id, content, author_role, author_label, color, pinned, created_by_type, created_by_id, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, 1, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&content)
    .bind(&author_role)
    .bind(&author_label)
    .bind(&color)
    .bind(actor_type)
    .bind(&actor_id)
    .bind(&now)
    .bind(&now)
    .execute(&state.pool)
    .await?;

    let row: WorkplaceNoteRow = sqlx::query_as(
        "SELECT id, content, author_role, author_label, color, pinned, created_by_type, created_by_id, created_at, updated_at \
         FROM workplace_notes WHERE id = ?",
    )
    .bind(&id)
    .fetch_one(&state.pool)
    .await?;

    crate::telegram::spawn_notify_workplace_note(
        state.clone(),
        row.author_role.clone(),
        row.author_label.clone(),
        row.content.clone(),
        row.created_by_type.clone(),
    );

    Ok((StatusCode::CREATED, Json(row_to_dto(row))))
}

#[utoipa::path(
    patch,
    path = "/api/v1/workplace/notes/{id}",
    tag = "Workplace",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Workplace note ID")),
    request_body = UpdateWorkplaceNoteRequest,
    responses(
        (status = 200, description = "Note updated", body = WorkplaceNoteDto),
        (status = 400, description = "Validation error"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Only Executive or note creator can edit"),
        (status = 404, description = "Not found")
    )
)]
pub async fn update_workplace_note(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    Json(payload): Json<UpdateWorkplaceNoteRequest>,
) -> Result<Json<WorkplaceNoteDto>, AppError> {
    let existing: WorkplaceNoteRow = sqlx::query_as(
        "SELECT id, content, author_role, author_label, color, pinned, created_by_type, created_by_id, created_at, updated_at \
         FROM workplace_notes WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Workplace note not found".to_string()))?;

    if !can_modify(&principal, &existing) {
        return Err(AppError::Forbidden(
            "Hanya Executive atau pembuat catatan yang dapat mengubah note ini".to_string(),
        ));
    }

    let content = match payload.content.as_deref() {
        Some(c) => validate_content(c)?,
        None => existing.content,
    };
    let author_role = match payload.author_role.as_deref() {
        Some(r) => validate_role(r)?,
        None => existing.author_role,
    };
    if matches!(principal, Principal::ApiKey { .. }) && author_role == "executive" {
        return Err(AppError::Forbidden(
            "API key tidak dapat menggunakan role 'executive'".to_string(),
        ));
    }
    let author_label = match payload.author_label.as_deref() {
        Some(l) => validate_author_label(l)?,
        None => existing.author_label,
    };
    let color = match payload.color.as_deref() {
        Some(c) => validate_color(c)?,
        None => existing.color,
    };
    let pinned = payload
        .pinned
        .map(|p| if p { 1 } else { 0 })
        .unwrap_or(existing.pinned);
    let now = Utc::now().to_rfc3339();

    sqlx::query(
        "UPDATE workplace_notes SET content = ?, author_role = ?, author_label = ?, color = ?, pinned = ?, updated_at = ? WHERE id = ?",
    )
    .bind(&content)
    .bind(&author_role)
    .bind(&author_label)
    .bind(&color)
    .bind(pinned)
    .bind(&now)
    .bind(&id)
    .execute(&state.pool)
    .await?;

    let updated: WorkplaceNoteRow = sqlx::query_as(
        "SELECT id, content, author_role, author_label, color, pinned, created_by_type, created_by_id, created_at, updated_at \
         FROM workplace_notes WHERE id = ?",
    )
    .bind(&id)
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(row_to_dto(updated)))
}

#[utoipa::path(
    delete,
    path = "/api/v1/workplace/notes/{id}",
    tag = "Workplace",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Workplace note ID")),
    responses(
        (status = 204, description = "Note removed from board"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Only Executive or note creator can delete"),
        (status = 404, description = "Not found")
    )
)]
pub async fn delete_workplace_note(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    let existing: WorkplaceNoteRow = sqlx::query_as(
        "SELECT id, content, author_role, author_label, color, pinned, created_by_type, created_by_id, created_at, updated_at \
         FROM workplace_notes WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Workplace note not found".to_string()))?;

    if !can_modify(&principal, &existing) {
        return Err(AppError::Forbidden(
            "Hanya Executive atau pembuat catatan yang dapat menghapus note ini".to_string(),
        ));
    }

    sqlx::query("DELETE FROM workplace_notes WHERE id = ?")
        .bind(&id)
        .execute(&state.pool)
        .await?;

    Ok(StatusCode::NO_CONTENT)
}
