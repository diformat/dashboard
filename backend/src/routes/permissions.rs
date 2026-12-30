use std::collections::{HashMap, HashSet};

use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::Utc;
use serde_json::json;
use sqlx::{QueryBuilder, Sqlite};
use uuid::Uuid;

use crate::{
    auth::Principal,
    db::{record_activity, record_order_activity},
    error::AppError,
    models::{
        ApiScope, DecidePermissionRequest, ListPermissionsQuery, PermissionGateType,
        PermissionListResponse, PermissionRequestDto, PermissionStatus,
    },
    AppState,
};

#[derive(sqlx::FromRow)]
pub struct PermissionRow {
    pub id: String,
    pub gate_type: String,
    pub entity_type: String,
    pub entity_id: String,
    pub title: String,
    pub summary: String,
    pub payload_json: String,
    pub status: String,
    pub decision_note: Option<String>,
    pub decided_by: Option<String>,
    pub decided_at: Option<String>,
    pub created_by: String,
    pub created_at: String,
}

pub fn permission_row_to_dto(row: PermissionRow) -> PermissionRequestDto {
    let payload = serde_json::from_str(&row.payload_json).unwrap_or_else(|_| json!({}));
    PermissionRequestDto {
        id: row.id,
        gate_type: PermissionGateType::from_db(&row.gate_type),
        entity_type: row.entity_type,
        entity_id: row.entity_id,
        title: row.title,
        summary: row.summary,
        payload,
        status: PermissionStatus::from_db(&row.status),
        decision_note: row.decision_note,
        decided_by: row.decided_by,
        decided_at: row.decided_at,
        created_by: row.created_by,
        created_at: row.created_at,
    }
}

/// Inserts a new pending permission request or updates an existing pending one for the same
/// `(entity_type, entity_id, gate_type)` so re-running an agent never spams duplicate cards.
#[allow(clippy::too_many_arguments)]
pub async fn upsert_pending_permission(
    conn: &mut sqlx::SqliteConnection,
    gate_type: PermissionGateType,
    entity_type: &str,
    entity_id: &str,
    title: &str,
    summary: &str,
    payload: serde_json::Value,
    created_by: &str,
) -> Result<(), AppError> {
    let now = Utc::now().to_rfc3339();
    let payload_str = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());

    let existing: Option<(String,)> = sqlx::query_as(
        "SELECT id FROM permission_requests \
         WHERE entity_type = ? AND entity_id = ? AND gate_type = ? AND status = 'pending' LIMIT 1",
    )
    .bind(entity_type)
    .bind(entity_id)
    .bind(gate_type.as_str())
    .fetch_optional(&mut *conn)
    .await?;

    if let Some((existing_id,)) = existing {
        sqlx::query(
            "UPDATE permission_requests SET title = ?, summary = ?, payload_json = ?, created_by = ?, created_at = ? \
             WHERE id = ?",
        )
        .bind(title)
        .bind(summary)
        .bind(&payload_str)
        .bind(created_by)
        .bind(&now)
        .bind(&existing_id)
        .execute(&mut *conn)
        .await?;
    } else {
        let id = Uuid::now_v7().to_string();
        sqlx::query(
            "INSERT INTO permission_requests \
             (id, gate_type, entity_type, entity_id, title, summary, payload_json, status, created_by, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, 'pending', ?, ?)",
        )
        .bind(&id)
        .bind(gate_type.as_str())
        .bind(entity_type)
        .bind(entity_id)
        .bind(title)
        .bind(summary)
        .bind(&payload_str)
        .bind(created_by)
        .bind(&now)
        .execute(&mut *conn)
        .await?;
    }

    Ok(())
}

/// Resolves any pending permission requests matching `(entity_type, entity_id, gate_type)`
/// when an executive approves/rejects directly from the entity's own page.
pub async fn auto_resolve_pending_permissions<'e, E>(
    executor: E,
    entity_type: &str,
    entity_id: &str,
    gate_type: PermissionGateType,
    new_status: PermissionStatus,
    decided_by: &str,
    note: Option<&str>,
) -> Result<(), AppError>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let now = Utc::now().to_rfc3339();
    sqlx::query(
        "UPDATE permission_requests \
         SET status = ?, decision_note = COALESCE(?, decision_note), decided_by = ?, decided_at = ? \
         WHERE entity_type = ? AND entity_id = ? AND gate_type = ? AND status = 'pending'",
    )
    .bind(new_status.as_str())
    .bind(note)
    .bind(decided_by)
    .bind(&now)
    .bind(entity_type)
    .bind(entity_id)
    .bind(gate_type.as_str())
    .execute(executor)
    .await?;

    Ok(())
}

#[utoipa::path(
    get,
    path = "/api/v1/permissions",
    tag = "Inbox Permission",
    security(("bearer_auth" = [])),
    params(ListPermissionsQuery),
    responses(
        (status = 200, description = "List of unified approval requests", body = PermissionListResponse),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn list_permissions(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<ListPermissionsQuery>,
) -> Result<Json<PermissionListResponse>, AppError> {
    // Determine which gate types this principal may read (cross-scope isolation).
    let allowed_gates: Option<Vec<&'static str>> = match principal {
        Principal::Admin { .. } => None,
        Principal::ApiKey { ref scopes, .. } => {
            let mut allowed = Vec::new();
            if scopes.contains(&ApiScope::OrdersRead) {
                allowed.push("order_quote");
                allowed.push("order_outline");
                allowed.push("order_qa");
            }
            if scopes.contains(&ApiScope::ResearchRead) {
                allowed.push("research_idea");
            }
            if scopes.contains(&ApiScope::CarouselsRead) {
                allowed.push("carousel_publish");
            }
            if scopes.contains(&ApiScope::MarketingRead) {
                allowed.push("marketing_weekly_report");
            }
            if allowed.is_empty() {
                return Err(AppError::Forbidden(
                    "API key needs orders:read, research:read, carousels:read, or marketing:read scope"
                        .to_string(),
                ));
            }
            Some(allowed)
        }
    };

    let push_allowed_gates = |qb: &mut QueryBuilder<Sqlite>| {
        if let Some(ref gates) = allowed_gates {
            qb.push(" AND gate_type IN (");
            let mut sep = qb.separated(", ");
            for g in gates {
                sep.push_bind(*g);
            }
            sep.push_unseparated(")");
        }
    };

    let mut pending_qb: QueryBuilder<Sqlite> =
        QueryBuilder::new("SELECT COUNT(*) FROM permission_requests WHERE status = 'pending'");
    push_allowed_gates(&mut pending_qb);
    let (pending_count,): (i64,) = pending_qb.build_query_as().fetch_one(&state.pool).await?;

    let status_filter = query
        .status
        .as_deref()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty() && s != "all");

    let gate_filter = query
        .gate_type
        .as_deref()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty() && s != "all");

    let mut count_qb: QueryBuilder<Sqlite> =
        QueryBuilder::new("SELECT COUNT(*) FROM permission_requests WHERE 1=1");
    push_allowed_gates(&mut count_qb);
    if let Some(ref st) = status_filter {
        count_qb.push(" AND status = ").push_bind(st.clone());
    }
    if let Some(ref gt) = gate_filter {
        count_qb.push(" AND gate_type = ").push_bind(gt.clone());
    }
    let (total,): (i64,) = count_qb.build_query_as().fetch_one(&state.pool).await?;

    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
        "SELECT id, gate_type, entity_type, entity_id, title, summary, payload_json, \
         status, decision_note, decided_by, decided_at, created_by, created_at \
         FROM permission_requests WHERE 1=1",
    );
    push_allowed_gates(&mut qb);
    if let Some(ref st) = status_filter {
        qb.push(" AND status = ").push_bind(st.clone());
    }
    if let Some(ref gt) = gate_filter {
        qb.push(" AND gate_type = ").push_bind(gt.clone());
    }

    qb.push(" ORDER BY CASE WHEN status = 'pending' THEN 0 ELSE 1 END, created_at DESC LIMIT 200");

    let rows: Vec<PermissionRow> = qb.build_query_as().fetch_all(&state.pool).await?;

    let order_ids: Vec<String> = rows
        .iter()
        .filter(|r| r.entity_type == "order")
        .map(|r| r.entity_id.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    let mut order_meta_map: HashMap<String, OrderNotificationMetaRow> = HashMap::new();
    if !order_ids.is_empty() {
        let mut oqb: QueryBuilder<Sqlite> = QueryBuilder::new(
            "SELECT id, order_code, client_name, deadline_at, report_type, package_type, status, generated_docx_filename \
             FROM orders WHERE id IN (",
        );
        let mut separated = oqb.separated(", ");
        for oid in &order_ids {
            separated.push_bind(oid);
        }
        separated.push_unseparated(")");
        let meta_rows: Vec<OrderNotificationMetaRow> =
            oqb.build_query_as().fetch_all(&state.pool).await?;
        for meta in meta_rows {
            order_meta_map.insert(meta.id.clone(), meta);
        }
    }

    let items = rows
        .into_iter()
        .map(|row| {
            let mut dto = permission_row_to_dto(row);
            if dto.entity_type == "order" {
                if let Some(meta) = order_meta_map.get(&dto.entity_id) {
                    if !dto.payload.is_object() {
                        dto.payload = json!({});
                    }
                    if let Some(obj) = dto.payload.as_object_mut() {
                        obj.insert("order_code".to_string(), json!(meta.order_code));
                        obj.insert("client_name".to_string(), json!(meta.client_name));
                        obj.insert("deadline_at".to_string(), json!(meta.deadline_at));
                        obj.insert("report_type".to_string(), json!(meta.report_type));
                        obj.insert("package_type".to_string(), json!(meta.package_type));
                        obj.insert("order_status".to_string(), json!(meta.status));
                        obj.insert(
                            "generated_docx_filename".to_string(),
                            json!(meta.generated_docx_filename),
                        );
                    }
                }
            }
            dto
        })
        .collect();

    Ok(Json(PermissionListResponse {
        items,
        pending_count,
        total,
    }))
}

#[derive(sqlx::FromRow)]
struct OrderNotificationMetaRow {
    id: String,
    order_code: String,
    client_name: String,
    deadline_at: String,
    report_type: String,
    package_type: String,
    status: String,
    generated_docx_filename: Option<String>,
}

#[utoipa::path(
    post,
    path = "/api/v1/permissions/{id}/decide",
    tag = "Inbox Permission",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Permission request ID")),
    request_body = DecidePermissionRequest,
    responses(
        (status = 200, description = "Decision applied atomically", body = PermissionRequestDto),
        (status = 400, description = "Invalid decision"),
        (status = 403, description = "Admin only"),
        (status = 404, description = "Not found"),
        (status = 409, description = "Already decided or entity state moved")
    )
)]
pub async fn decide_permission(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    Json(payload): Json<DecidePermissionRequest>,
) -> Result<Json<PermissionRequestDto>, AppError> {
    principal.require_admin()?;
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let approve = match payload.decision.trim().to_lowercase().as_str() {
        "approve" | "approved" => true,
        "reject" | "rejected" => false,
        other => {
            return Err(AppError::BadRequest(format!(
                "Invalid decision '{other}': expected 'approve' or 'reject'"
            )));
        }
    };
    let next_perm_status = if approve {
        PermissionStatus::Approved
    } else {
        PermissionStatus::Rejected
    };
    let decision_note = payload
        .note
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let row: PermissionRow = sqlx::query_as(
        "SELECT id, gate_type, entity_type, entity_id, title, summary, payload_json, \
         status, decision_note, decided_by, decided_at, created_by, created_at \
         FROM permission_requests WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Permission request not found".to_string()))?;

    if row.status != "pending" {
        return Err(AppError::Conflict(format!(
            "Permission request already decided (status: '{}')",
            row.status
        )));
    }

    let now = Utc::now().to_rfc3339();
    let gate = PermissionGateType::from_db(&row.gate_type);

    let mut tx = state.pool.begin().await?;

    let cas_res = sqlx::query(
        "UPDATE permission_requests \
         SET status = ?, decision_note = ?, decided_by = ?, decided_at = ? \
         WHERE id = ? AND status = 'pending'",
    )
    .bind(next_perm_status.as_str())
    .bind(&decision_note)
    .bind(&actor_label)
    .bind(&now)
    .bind(&id)
    .execute(&mut *tx)
    .await?;

    if cas_res.rows_affected() == 0 {
        return Err(AppError::Conflict(
            "Permission request already decided".to_string(),
        ));
    }

    // Apply downstream state transitions per gate with existence & state checks
    match gate {
        PermissionGateType::OrderQuote => {
            let current: Option<(String,)> =
                sqlx::query_as("SELECT status FROM orders WHERE id = ?")
                    .bind(&row.entity_id)
                    .fetch_optional(&mut *tx)
                    .await?;
            let Some((order_status,)) = current else {
                return Err(AppError::NotFound("Order tidak ditemukan".to_string()));
            };
            if order_status != "intake_pending" && order_status != "quoted" {
                return Err(AppError::Conflict(format!(
                    "Order sudah berada di tahap '{order_status}', gerbang quote tidak lagi relevan."
                )));
            }
            if approve && order_status == "intake_pending" {
                sqlx::query("UPDATE orders SET status = 'quoted', updated_at = ? WHERE id = ?")
                    .bind(&now)
                    .bind(&row.entity_id)
                    .execute(&mut *tx)
                    .await?;
            }
            record_order_activity(
                &mut *tx,
                &row.entity_id,
                actor_type,
                &actor_id,
                &actor_label,
                if approve {
                    "quote_approved"
                } else {
                    "quote_rejected"
                },
                json!({ "note": decision_note }),
            )
            .await?;
        }
        PermissionGateType::OrderOutline => {
            let current: Option<(String,)> =
                sqlx::query_as("SELECT status FROM orders WHERE id = ?")
                    .bind(&row.entity_id)
                    .fetch_optional(&mut *tx)
                    .await?;
            let Some((order_status,)) = current else {
                return Err(AppError::NotFound("Order tidak ditemukan".to_string()));
            };
            if order_status != "outline_approval" {
                return Err(AppError::Conflict(format!(
                    "Order sudah berada di tahap '{order_status}', bukan 'outline_approval'."
                )));
            }
            let next_order_status = if approve { "drafting" } else { "quoted" };
            sqlx::query("UPDATE orders SET status = ?, updated_at = ? WHERE id = ?")
                .bind(next_order_status)
                .bind(&now)
                .bind(&row.entity_id)
                .execute(&mut *tx)
                .await?;
            record_order_activity(
                &mut *tx,
                &row.entity_id,
                actor_type,
                &actor_id,
                &actor_label,
                if approve {
                    "outline_approved"
                } else {
                    "outline_rejected"
                },
                json!({ "to": next_order_status, "note": decision_note }),
            )
            .await?;
        }
        PermissionGateType::OrderQa => {
            let current: Option<(String,)> =
                sqlx::query_as("SELECT status FROM orders WHERE id = ?")
                    .bind(&row.entity_id)
                    .fetch_optional(&mut *tx)
                    .await?;
            let Some((order_status,)) = current else {
                return Err(AppError::NotFound("Order tidak ditemukan".to_string()));
            };
            if order_status != "qa_review" {
                return Err(AppError::Conflict(format!(
                    "Order sudah berada di tahap '{order_status}', bukan 'qa_review'."
                )));
            }
            let next_order_status = if approve { "ready_to_send" } else { "drafting" };
            sqlx::query("UPDATE orders SET status = ?, updated_at = ? WHERE id = ?")
                .bind(next_order_status)
                .bind(&now)
                .bind(&row.entity_id)
                .execute(&mut *tx)
                .await?;
            record_order_activity(
                &mut *tx,
                &row.entity_id,
                actor_type,
                &actor_id,
                &actor_label,
                if approve {
                    "qa_approved"
                } else {
                    "qa_rejected"
                },
                json!({ "to": next_order_status, "note": decision_note }),
            )
            .await?;
        }
        PermissionGateType::ResearchIdea => {
            let next_idea_status = if approve { "approved" } else { "rejected" };
            let res =
                sqlx::query("UPDATE research_ideas SET status = ?, updated_at = ? WHERE id = ?")
                    .bind(next_idea_status)
                    .bind(&now)
                    .bind(&row.entity_id)
                    .execute(&mut *tx)
                    .await?;
            if res.rows_affected() == 0 {
                return Err(AppError::NotFound(
                    "Research idea tidak ditemukan".to_string(),
                ));
            }
        }
        PermissionGateType::CarouselPublish => {
            let current: Option<(String,)> =
                sqlx::query_as("SELECT status FROM carousels WHERE id = ?")
                    .bind(&row.entity_id)
                    .fetch_optional(&mut *tx)
                    .await?;
            let Some((carousel_status,)) = current else {
                return Err(AppError::NotFound("Carousel tidak ditemukan".to_string()));
            };
            if carousel_status != "in_review" {
                return Err(AppError::Conflict(format!(
                    "Carousel sudah berada di status '{carousel_status}', bukan 'in_review'."
                )));
            }
            let next_carousel_status = if approve { "ready" } else { "draft" };
            sqlx::query("UPDATE carousels SET status = ?, updated_at = ? WHERE id = ?")
                .bind(next_carousel_status)
                .bind(&now)
                .bind(&row.entity_id)
                .execute(&mut *tx)
                .await?;
            record_activity(
                &mut *tx,
                &row.entity_id,
                actor_type,
                &actor_id,
                &actor_label,
                "status_changed",
                json!({ "from": "in_review", "to": next_carousel_status, "via": "inbox_permission", "note": decision_note }),
            )
            .await?;
        }
        PermissionGateType::MarketingWeeklyReport => {
            let res = if approve {
                sqlx::query(
                    "UPDATE marketing_weekly_reports \
                     SET status = 'acknowledged', executive_note = COALESCE(?, executive_note), \
                         acknowledged_by = ?, acknowledged_at = ?, updated_at = ? \
                     WHERE id = ?",
                )
                .bind(&decision_note)
                .bind(&actor_label)
                .bind(&now)
                .bind(&now)
                .bind(&row.entity_id)
                .execute(&mut *tx)
                .await?
            } else {
                sqlx::query(
                    "UPDATE marketing_weekly_reports \
                     SET status = 'revision_requested', executive_note = COALESCE(?, executive_note), \
                         acknowledged_by = NULL, acknowledged_at = NULL, updated_at = ? \
                     WHERE id = ?",
                )
                .bind(&decision_note)
                .bind(&now)
                .bind(&row.entity_id)
                .execute(&mut *tx)
                .await?
            };
            if res.rows_affected() == 0 {
                return Err(AppError::NotFound(
                    "Laporan marketing tidak ditemukan".to_string(),
                ));
            }
        }
    }

    tx.commit().await?;

    let updated: PermissionRow = sqlx::query_as(
        "SELECT id, gate_type, entity_type, entity_id, title, summary, payload_json, \
         status, decision_note, decided_by, decided_at, created_by, created_at \
         FROM permission_requests WHERE id = ?",
    )
    .bind(&id)
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(permission_row_to_dto(updated)))
}
