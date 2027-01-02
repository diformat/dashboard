use std::collections::{HashMap, HashSet};

use axum::{
    extract::{Multipart, Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, Duration, Utc};
use rand::{distributions::Alphanumeric, Rng};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{QueryBuilder, Sqlite, SqlitePool};
use uuid::Uuid;

use crate::{
    agents::{
        collect_outline_confirmation_items, collect_qa_confirmation_items,
        compose_confirmation_checklist_wa, compose_wa_reply_draft_from_ctx,
        compute_order_followup_missing, permission_payload_for_quote, reconcile_wa_reply_draft,
        run_agent1_guideline_and_quote, run_agent2_draft_sections, run_agent2_outline,
        run_agent3_qa_review, run_flywheel_anonymizer, OrderAgentInput, WaDraftContext,
    },
    auth::Principal,
    db::record_order_activity,
    docx_engine::{build_formatted_docx, extract_text_from_upload},
    error::AppError,
    media::{sanitize_filename, validate_image_bytes},
    models::{
        ApiScope, DraftChapter, ExtractedGuideline, ListOrdersQuery, OrderActivityDto,
        OrderDetailDto, OrderDto, OrderFileDto, OrderListResponse, OrderPricingConfig,
        OrderPricingConfigResponse, OrderRevisionDto, OrderRevisionFileMeta,
        OrderRevisionPreviewFile, OrderStatsResponse, OrderStatus, OrderStatusCounts,
        OutlineChapter, PackageType, PermissionGateType, PermissionStatus,
        PublicOrderCreateResponse, PublicOrderReadRequest, PublicOrderStatusQuery,
        PublicOrderStatusResponse, PublicPricingResponse, QaReport, QuoteEstimate, ReportType,
        ResearchIdeaDto, TransitionOrderStateRequest, UpdateOrderPricingConfigRequest,
        UpdateOrderRequest, UploadOrderDocxResponse, UploadQaPreviewsResponse,
        WorkerStageSubmitRequest,
    },
    routes::{
        permissions::{
            auto_resolve_pending_permissions, permission_row_to_dto, upsert_pending_permission,
            PermissionRow,
        },
        research::fetch_research_idea,
    },
    AppState,
};

const MAX_ORDER_FILE_BYTES: usize = 15 * 1024 * 1024;
const MAX_ORDER_SCANNED_DOCS: usize = 15;
const MAX_ORDER_PHOTOS: usize = 10;
const MAX_ORDER_RAW_DOCS: usize = 3;
const MAX_ORDER_GUIDELINES: usize = 3;
const MAX_ORDER_META_CHARS: usize = 160;

fn max_files_for_kind(kind: &str) -> usize {
    match kind {
        "scanned_doc" => MAX_ORDER_SCANNED_DOCS,
        "photo" => MAX_ORDER_PHOTOS,
        "raw_docx" => MAX_ORDER_RAW_DOCS,
        "guideline" => MAX_ORDER_GUIDELINES,
        _ => 3,
    }
}

fn kind_display_label(kind: &str) -> &'static str {
    match kind {
        "scanned_doc" => "Scan Dokumen",
        "photo" => "Foto Dokumentasi",
        "raw_docx" => "Dokumen Mentah",
        "guideline" => "Buku Panduan",
        _ => "File Lainnya",
    }
}

#[derive(Clone, sqlx::FromRow)]
struct OrderRow {
    id: String,
    order_code: String,
    client_name: String,
    client_wa: String,
    major: String,
    institution_name: String,
    report_type: String,
    package_type: String,
    deadline_at: String,
    status: String,
    raw_notes: String,
    guideline_text: String,
    raw_docx_extracted_text: String,
    extracted_guideline_json: Option<String>,
    quote_estimate_json: Option<String>,
    wa_reply_draft: Option<String>,
    outline_json: Option<String>,
    draft_sections_json: Option<String>,
    generated_docx_key: Option<String>,
    generated_docx_filename: Option<String>,
    generated_docx_size_bytes: Option<i64>,
    qa_report_json: Option<String>,
    flywheel_idea_id: Option<String>,
    created_by: String,
    created_at: String,
    updated_at: String,
    completed_at: Option<String>,
}

#[derive(sqlx::FromRow)]
struct OrderFileRow {
    id: String,
    order_id: String,
    file_kind: String,
    storage_key: String,
    filename: String,
    mime_type: String,
    size_bytes: i64,
    created_at: String,
}

#[derive(sqlx::FromRow)]
struct OrderActivityRow {
    id: String,
    order_id: String,
    actor_type: String,
    actor_id: String,
    actor_label: String,
    action: String,
    details: String,
    created_at: String,
}

#[derive(sqlx::FromRow)]
struct OrderRevisionRow {
    id: String,
    order_id: String,
    revision_number: i64,
    trigger_event: String,
    status_at_snapshot: String,
    note: Option<String>,
    raw_notes_snapshot: String,
    guideline_text_snapshot: String,
    raw_docx_extracted_text_snapshot: String,
    client_files_json: String,
    draft_sections_json: Option<String>,
    generated_docx_key: Option<String>,
    generated_docx_filename: Option<String>,
    generated_docx_size_bytes: Option<i64>,
    qa_report_json: Option<String>,
    qa_preview_files_json: String,
    created_by: String,
    created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredRevisionPreview {
    filename: String,
    storage_key: String,
    mime_type: String,
    size_bytes: i64,
}

#[derive(sqlx::FromRow)]
struct LatestRevisionCheckRow {
    revision_number: i64,
    generated_docx_key: Option<String>,
    qa_report_json: Option<String>,
    raw_notes_snapshot: String,
    guideline_text_snapshot: String,
    qa_preview_files_json: String,
}

fn revision_row_to_dto(row: OrderRevisionRow, state: &AppState) -> OrderRevisionDto {
    let client_files: Vec<OrderRevisionFileMeta> =
        serde_json::from_str(&row.client_files_json).unwrap_or_default();
    let draft_sections: Option<Vec<DraftChapter>> = row
        .draft_sections_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());
    let qa_report: Option<QaReport> = row
        .qa_report_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());
    let stored_previews: Vec<StoredRevisionPreview> =
        serde_json::from_str(&row.qa_preview_files_json).unwrap_or_default();
    let qa_preview_files = stored_previews
        .into_iter()
        .map(|p| OrderRevisionPreviewFile {
            url: state.storage.public_url(&p.storage_key),
            filename: p.filename,
            storage_key: p.storage_key,
            mime_type: p.mime_type,
            size_bytes: p.size_bytes,
        })
        .collect();
    let _ = row.generated_docx_key;

    OrderRevisionDto {
        id: row.id,
        order_id: row.order_id,
        revision_number: row.revision_number,
        trigger_event: row.trigger_event,
        status_at_snapshot: OrderStatus::from_db(&row.status_at_snapshot),
        note: row.note,
        raw_notes_snapshot: row.raw_notes_snapshot,
        guideline_text_snapshot: row.guideline_text_snapshot,
        raw_docx_extracted_text_snapshot: row.raw_docx_extracted_text_snapshot,
        client_files,
        draft_sections,
        generated_docx_filename: row.generated_docx_filename,
        generated_docx_size_bytes: row.generated_docx_size_bytes,
        qa_report,
        qa_preview_files,
        created_by: row.created_by,
        created_at: row.created_at,
    }
}

async fn recompute_raw_docx_extracted_text(
    state: &AppState,
    order_id: &str,
) -> Result<String, AppError> {
    let raw_docs: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT storage_key, filename, mime_type FROM order_files \
         WHERE order_id = ? AND file_kind = 'raw_docx' ORDER BY created_at ASC",
    )
    .bind(order_id)
    .fetch_all(&state.pool)
    .await?;

    let mut chunks: Vec<String> = Vec::new();
    for (storage_key, filename, mime_type) in raw_docs {
        if let Ok(bytes) = state.storage.get_object(&storage_key).await {
            let txt = extract_text_from_upload(&bytes, &filename, &mime_type);
            let trimmed = txt.trim();
            if !trimmed.is_empty() {
                chunks.push(trimmed.to_string());
            }
        }
    }

    let joined = chunks.join("\n\n");
    let now = Utc::now().to_rfc3339();
    sqlx::query("UPDATE orders SET raw_docx_extracted_text = ?, updated_at = ? WHERE id = ?")
        .bind(&joined)
        .bind(&now)
        .bind(order_id)
        .execute(&state.pool)
        .await?;

    Ok(joined)
}

async fn is_docx_key_referenced_in_revisions(
    pool: &SqlitePool,
    order_id: &str,
    key: &str,
) -> Result<bool, AppError> {
    let found: Option<(i64,)> = sqlx::query_as(
        "SELECT 1 FROM order_revisions WHERE order_id = ? AND generated_docx_key = ? LIMIT 1",
    )
    .bind(order_id)
    .bind(key)
    .fetch_optional(pool)
    .await?;
    Ok(found.is_some())
}

async fn referenced_preview_keys_in_revisions(
    pool: &SqlitePool,
    order_id: &str,
) -> Result<HashSet<String>, AppError> {
    let rows: Vec<(String,)> =
        sqlx::query_as("SELECT qa_preview_files_json FROM order_revisions WHERE order_id = ?")
            .bind(order_id)
            .fetch_all(pool)
            .await?;

    let mut keys = HashSet::new();
    for (json_str,) in rows {
        let previews: Vec<StoredRevisionPreview> =
            serde_json::from_str(&json_str).unwrap_or_default();
        for p in previews {
            keys.insert(p.storage_key);
        }
    }
    Ok(keys)
}

async fn archive_order_revision(
    conn: &mut sqlx::SqliteConnection,
    row: &OrderRow,
    trigger_event: &str,
    note: Option<&str>,
    created_by: &str,
    skip_if_artifact_already_archived: bool,
) -> Result<Option<i64>, AppError> {
    if skip_if_artifact_already_archived
        && row.generated_docx_key.is_none()
        && row.qa_report_json.is_none()
    {
        return Ok(None);
    }

    if skip_if_artifact_already_archived {
        let already: Option<(i64,)> = sqlx::query_as(
            "SELECT 1 FROM order_revisions \
             WHERE order_id = ? AND generated_docx_key IS ? AND qa_report_json IS ? LIMIT 1",
        )
        .bind(&row.id)
        .bind(&row.generated_docx_key)
        .bind(&row.qa_report_json)
        .fetch_optional(&mut *conn)
        .await?;
        if already.is_some() {
            return Ok(None);
        }
    }

    let files: Vec<OrderFileRow> = sqlx::query_as(
        "SELECT id, order_id, file_kind, storage_key, filename, mime_type, size_bytes, created_at \
         FROM order_files WHERE order_id = ? ORDER BY created_at ASC",
    )
    .bind(&row.id)
    .fetch_all(&mut *conn)
    .await?;

    let mut client_files: Vec<OrderRevisionFileMeta> = Vec::new();
    let mut qa_previews: Vec<StoredRevisionPreview> = Vec::new();
    for f in files {
        if f.file_kind == "qa_preview" {
            qa_previews.push(StoredRevisionPreview {
                filename: f.filename,
                storage_key: f.storage_key,
                mime_type: f.mime_type,
                size_bytes: f.size_bytes,
            });
        } else {
            client_files.push(OrderRevisionFileMeta {
                id: f.id,
                file_kind: f.file_kind,
                filename: f.filename,
                mime_type: f.mime_type,
                size_bytes: f.size_bytes,
                created_at: f.created_at,
            });
        }
    }

    let client_files_json =
        serde_json::to_string(&client_files).unwrap_or_else(|_| "[]".to_string());
    let qa_preview_files_json =
        serde_json::to_string(&qa_previews).unwrap_or_else(|_| "[]".to_string());

    let latest: Option<LatestRevisionCheckRow> = sqlx::query_as(
        "SELECT revision_number, generated_docx_key, qa_report_json, raw_notes_snapshot, \
         guideline_text_snapshot, qa_preview_files_json \
         FROM order_revisions WHERE order_id = ? ORDER BY revision_number DESC LIMIT 1",
    )
    .bind(&row.id)
    .fetch_optional(&mut *conn)
    .await?;

    if !skip_if_artifact_already_archived {
        if let Some(ref prev) = latest {
            if prev.generated_docx_key == row.generated_docx_key
                && prev.qa_report_json == row.qa_report_json
                && prev.raw_notes_snapshot == row.raw_notes
                && prev.guideline_text_snapshot == row.guideline_text
                && prev.qa_preview_files_json == qa_preview_files_json
            {
                return Ok(None);
            }
        }
    }

    let next_num = latest.map(|l| l.revision_number + 1).unwrap_or(1);
    let rev_id = Uuid::now_v7().to_string();
    let now = Utc::now().to_rfc3339();

    sqlx::query(
        "INSERT INTO order_revisions \
         (id, order_id, revision_number, trigger_event, status_at_snapshot, note, \
          raw_notes_snapshot, guideline_text_snapshot, raw_docx_extracted_text_snapshot, \
          client_files_json, draft_sections_json, generated_docx_key, generated_docx_filename, \
          generated_docx_size_bytes, qa_report_json, qa_preview_files_json, created_by, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&rev_id)
    .bind(&row.id)
    .bind(next_num)
    .bind(trigger_event)
    .bind(&row.status)
    .bind(note)
    .bind(&row.raw_notes)
    .bind(&row.guideline_text)
    .bind(&row.raw_docx_extracted_text)
    .bind(&client_files_json)
    .bind(&row.draft_sections_json)
    .bind(&row.generated_docx_key)
    .bind(&row.generated_docx_filename)
    .bind(row.generated_docx_size_bytes)
    .bind(&row.qa_report_json)
    .bind(&qa_preview_files_json)
    .bind(created_by)
    .bind(&now)
    .execute(&mut *conn)
    .await?;

    Ok(Some(next_num))
}

struct PendingOrderFile {
    file_kind: String,
    filename: String,
    mime_type: String,
    ext: String,
    bytes: Vec<u8>,
}

fn file_row_to_dto(row: OrderFileRow, state: &AppState) -> OrderFileDto {
    let url = state.storage.public_url(&row.storage_key);
    OrderFileDto {
        id: row.id,
        order_id: row.order_id,
        file_kind: row.file_kind,
        storage_key: row.storage_key,
        url,
        filename: row.filename,
        mime_type: row.mime_type,
        size_bytes: row.size_bytes,
        created_at: row.created_at,
    }
}

fn order_row_to_dto(row: OrderRow, files: Vec<OrderFileDto>) -> OrderDto {
    let extracted_guideline: Option<ExtractedGuideline> = row
        .extracted_guideline_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());
    let quote_estimate: Option<QuoteEstimate> = row
        .quote_estimate_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());
    let outline: Option<Vec<OutlineChapter>> = row
        .outline_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());
    let draft_sections: Option<Vec<DraftChapter>> = row
        .draft_sections_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());
    let qa_report: Option<QaReport> = row
        .qa_report_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());

    OrderDto {
        id: row.id,
        order_code: row.order_code,
        client_name: row.client_name,
        client_wa: row.client_wa,
        major: row.major,
        institution_name: row.institution_name,
        report_type: ReportType::from_db(&row.report_type),
        package_type: PackageType::from_db(&row.package_type),
        deadline_at: row.deadline_at,
        status: OrderStatus::from_db(&row.status),
        raw_notes: row.raw_notes,
        guideline_text: row.guideline_text,
        raw_docx_extracted_text: row.raw_docx_extracted_text,
        extracted_guideline,
        quote_estimate,
        wa_reply_draft: row.wa_reply_draft,
        outline,
        draft_sections,
        generated_docx_filename: row.generated_docx_filename,
        generated_docx_size_bytes: row.generated_docx_size_bytes,
        qa_report,
        flywheel_idea_id: row.flywheel_idea_id,
        created_by: row.created_by,
        created_at: row.created_at,
        updated_at: row.updated_at,
        completed_at: row.completed_at,
        files,
    }
}

fn generate_order_code() -> String {
    let suffix: String = rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .filter(|b| b.is_ascii_alphanumeric())
        .take(4)
        .map(|b| (b as char).to_ascii_uppercase())
        .collect();
    let date_part = Utc::now().format("%y%m%d");
    format!("DF-{date_part}-{suffix}")
}

fn normalize_deadline(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok((Utc::now() + Duration::days(3)).to_rfc3339());
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Ok(dt.with_timezone(&Utc).to_rfc3339());
    }
    // Accept YYYY-MM-DD or YYYY-MM-DDTHH:MM from HTML inputs
    if let Ok(ndt) = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M") {
        return Ok(DateTime::<Utc>::from_naive_utc_and_offset(ndt, Utc).to_rfc3339());
    }
    if let Ok(nd) = chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        let ndt = nd.and_hms_opt(17, 0, 0).expect("valid time");
        return Ok(DateTime::<Utc>::from_naive_utc_and_offset(ndt, Utc).to_rfc3339());
    }
    Err(AppError::BadRequest(format!(
        "Invalid deadline_at format: {raw}"
    )))
}

fn sniff_order_image_bytes(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.len() >= 8 && bytes[0..8] == [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A] {
        return Some(("image/png", "png"));
    }
    if bytes.len() >= 3 && bytes[0..3] == [0xFF, 0xD8, 0xFF] {
        return Some(("image/jpeg", "jpg"));
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("image/webp", "webp"));
    }
    if bytes.len() >= 6 && (&bytes[0..6] == b"GIF87a" || &bytes[0..6] == b"GIF89a") {
        return Some(("image/gif", "gif"));
    }
    if bytes.len() >= 2 && &bytes[0..2] == b"BM" {
        return Some(("image/bmp", "bmp"));
    }
    if bytes.len() >= 12
        && &bytes[4..8] == b"ftyp"
        && (&bytes[8..12] == b"avif" || &bytes[8..12] == b"avis")
    {
        return Some(("image/avif", "avif"));
    }
    None
}

fn sanitize_ascii_disposition_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && !matches!(c, '"' | '\\' | ';') {
                c
            } else {
                '_'
            }
        })
        .take(120)
        .collect();
    if cleaned.is_empty() {
        "document.docx".to_string()
    } else {
        cleaned
    }
}

fn validate_order_upload(
    filename: &str,
    bytes: &[u8],
    kind: &str,
) -> Result<(String, String), AppError> {
    if bytes.is_empty() {
        return Err(AppError::BadRequest(format!("File '{filename}' is empty")));
    }
    if bytes.len() > MAX_ORDER_FILE_BYTES {
        return Err(AppError::PayloadTooLarge(format!(
            "File '{filename}' exceeds 15 MB limit"
        )));
    }
    let raw_ext = filename
        .rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .unwrap_or_default();

    if kind == "photo" {
        let Some((mime, ext)) = sniff_order_image_bytes(bytes) else {
            return Err(AppError::BadRequest(format!(
                "File '{filename}' bukan gambar yang valid (PNG, JPEG/JFIF, WebP, GIF, BMP, atau AVIF)."
            )));
        };
        return Ok((mime.to_string(), ext.to_string()));
    }

    let allowed = match kind {
        "raw_docx" => matches!(raw_ext.as_str(), "docx" | "txt" | "md"),
        "scanned_doc" => matches!(
            raw_ext.as_str(),
            "pdf" | "png" | "jpg" | "jpeg" | "jfif" | "webp" | "gif" | "bmp" | "avif"
        ),
        "guideline" => matches!(
            raw_ext.as_str(),
            "pdf"
                | "docx"
                | "txt"
                | "md"
                | "png"
                | "jpg"
                | "jpeg"
                | "jfif"
                | "webp"
                | "gif"
                | "bmp"
                | "avif"
        ),
        _ => false,
    };

    if !allowed {
        if matches!(kind, "guideline" | "scanned_doc") {
            if let Some((mime, ext)) = sniff_order_image_bytes(bytes) {
                return Ok((mime.to_string(), ext.to_string()));
            }
        }
        return Err(AppError::BadRequest(format!(
            "Unsupported file extension '.{raw_ext}' for field '{kind}' ({filename})"
        )));
    }

    if matches!(
        raw_ext.as_str(),
        "png" | "jpg" | "jpeg" | "jfif" | "webp" | "gif" | "bmp" | "avif"
    ) {
        let Some((mime, ext)) = sniff_order_image_bytes(bytes) else {
            return Err(AppError::BadRequest(format!(
                "File '{filename}' bukan gambar yang valid."
            )));
        };
        return Ok((mime.to_string(), ext.to_string()));
    }

    if raw_ext == "docx" && (bytes.len() < 4 || &bytes[0..4] != b"PK\x03\x04") {
        return Err(AppError::BadRequest(format!(
            "File '{filename}' bukan arsip .docx (OOXML) yang valid."
        )));
    }

    if raw_ext == "pdf" && (bytes.len() < 5 || &bytes[0..5] != b"%PDF-") {
        return Err(AppError::BadRequest(format!(
            "File '{filename}' bukan dokumen .pdf yang valid."
        )));
    }

    let (mime, normalized_ext) = match raw_ext.as_str() {
        "docx" => (
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "docx",
        ),
        "pdf" => ("application/pdf", "pdf"),
        "txt" => ("text/plain; charset=utf-8", "txt"),
        "md" => ("text/plain; charset=utf-8", "md"),
        _ => ("application/octet-stream", raw_ext.as_str()),
    };

    Ok((mime.to_string(), normalized_ext.to_string()))
}

async fn fetch_order_files_map(
    state: &AppState,
    order_ids: &[String],
) -> Result<HashMap<String, Vec<OrderFileDto>>, AppError> {
    let mut map: HashMap<String, Vec<OrderFileDto>> = HashMap::new();
    if order_ids.is_empty() {
        return Ok(map);
    }

    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
        "SELECT id, order_id, file_kind, storage_key, filename, mime_type, size_bytes, created_at \
         FROM order_files WHERE order_id IN (",
    );
    let mut sep = qb.separated(", ");
    for id in order_ids {
        sep.push_bind(id);
    }
    sep.push_unseparated(") ORDER BY created_at ASC");

    let rows: Vec<OrderFileRow> = qb.build_query_as().fetch_all(&state.pool).await?;
    for row in rows {
        let oid = row.order_id.clone();
        map.entry(oid)
            .or_default()
            .push(file_row_to_dto(row, state));
    }
    Ok(map)
}

async fn fetch_order_row(state: &AppState, id: &str) -> Result<OrderRow, AppError> {
    sqlx::query_as(
        "SELECT id, order_code, client_name, client_wa, major, institution_name, report_type, package_type, deadline_at, \
         status, raw_notes, guideline_text, raw_docx_extracted_text, extracted_guideline_json, \
         quote_estimate_json, wa_reply_draft, outline_json, draft_sections_json, \
         generated_docx_key, generated_docx_filename, generated_docx_size_bytes, qa_report_json, \
         flywheel_idea_id, created_by, created_at, updated_at, completed_at \
         FROM orders WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Order not found".to_string()))
}

async fn fetch_order_detail(state: &AppState, id: &str) -> Result<OrderDetailDto, AppError> {
    let row = fetch_order_row(state, id).await?;
    let file_rows: Vec<OrderFileRow> = sqlx::query_as(
        "SELECT id, order_id, file_kind, storage_key, filename, mime_type, size_bytes, created_at \
         FROM order_files WHERE order_id = ? ORDER BY created_at ASC",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    let files = file_rows
        .into_iter()
        .map(|f| file_row_to_dto(f, state))
        .collect();

    let act_rows: Vec<OrderActivityRow> = sqlx::query_as(
        "SELECT id, order_id, actor_type, actor_id, actor_label, action, details, created_at \
         FROM order_activities WHERE order_id = ? ORDER BY created_at DESC LIMIT 100",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    let activities = act_rows
        .into_iter()
        .map(|a| OrderActivityDto {
            id: a.id,
            order_id: a.order_id,
            actor_type: a.actor_type,
            actor_id: a.actor_id,
            actor_label: a.actor_label,
            action: a.action,
            details: serde_json::from_str(&a.details).unwrap_or_else(|_| json!({})),
            created_at: a.created_at,
        })
        .collect();

    let perm_rows: Vec<PermissionRow> = sqlx::query_as(
        "SELECT id, gate_type, entity_type, entity_id, title, summary, payload_json, \
         status, decision_note, decided_by, decided_at, created_by, created_at \
         FROM permission_requests \
         WHERE entity_type = 'order' AND entity_id = ? AND status = 'pending' \
         ORDER BY created_at DESC",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    let pending_permissions = perm_rows.into_iter().map(permission_row_to_dto).collect();

    let rev_rows: Vec<OrderRevisionRow> = sqlx::query_as(
        "SELECT id, order_id, revision_number, trigger_event, status_at_snapshot, note, \
         raw_notes_snapshot, guideline_text_snapshot, raw_docx_extracted_text_snapshot, \
         client_files_json, draft_sections_json, generated_docx_key, generated_docx_filename, \
         generated_docx_size_bytes, qa_report_json, qa_preview_files_json, created_by, created_at \
         FROM order_revisions WHERE order_id = ? ORDER BY revision_number DESC",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    let revisions: Vec<OrderRevisionDto> = rev_rows
        .into_iter()
        .map(|r| revision_row_to_dto(r, state))
        .collect();
    let order = order_row_to_dto(row, files);
    let followup_missing = compute_order_followup_missing(&order, &revisions);
    let scout_requests =
        crate::routes::scout::fetch_order_scout_requests_internal(&state.pool, id).await?;

    Ok(OrderDetailDto {
        order,
        activities,
        pending_permissions,
        revisions,
        followup_missing,
        scout_requests,
    })
}

struct ParsedOrderMultipart {
    client_name: String,
    client_wa: String,
    major: String,
    institution_name: String,
    report_type: ReportType,
    package_type: PackageType,
    deadline_at: String,
    raw_notes: String,
    guideline_text: String,
    files: Vec<PendingOrderFile>,
}

fn sanitize_order_meta(raw: &str) -> String {
    raw.trim().chars().take(MAX_ORDER_META_CHARS).collect()
}

async fn parse_order_multipart(mut multipart: Multipart) -> Result<ParsedOrderMultipart, AppError> {
    let mut client_name = String::new();
    let mut client_wa = String::new();
    let mut major = String::new();
    let mut institution_name = String::new();
    let mut report_type = ReportType::Pkl;
    let mut package_type = PackageType::PaketLengkap;
    let mut deadline_raw = String::new();
    let mut raw_notes = String::new();
    let mut guideline_text = String::new();
    let mut files: Vec<PendingOrderFile> = Vec::new();
    let mut kind_counts: HashMap<&'static str, usize> = HashMap::new();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Failed reading multipart field: {e}")))?
    {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "client_name" => client_name = field.text().await.map_err(bad_mp)?,
            "client_wa" => client_wa = field.text().await.map_err(bad_mp)?,
            "major" | "jurusan" | "prodi" => major = field.text().await.map_err(bad_mp)?,
            "institution_name" | "instansi" | "nama_instansi" => {
                institution_name = field.text().await.map_err(bad_mp)?
            }
            "report_type" => {
                let v = field.text().await.map_err(bad_mp)?;
                report_type = ReportType::parse(&v)
                    .ok_or_else(|| AppError::BadRequest(format!("Invalid report_type '{v}'")))?;
            }
            "package_type" => {
                let v = field.text().await.map_err(bad_mp)?;
                package_type = PackageType::parse(&v)
                    .ok_or_else(|| AppError::BadRequest(format!("Invalid package_type '{v}'")))?;
            }
            "deadline_at" | "deadline" => deadline_raw = field.text().await.map_err(bad_mp)?,
            "raw_notes" | "notes" => raw_notes = field.text().await.map_err(bad_mp)?,
            "guideline_text" => guideline_text = field.text().await.map_err(bad_mp)?,
            "raw_docx" | "raw_docs" | "guideline_file" | "guideline" | "guidelines"
            | "scanned_doc" | "scanned_docs" | "scan_doc" | "scan_docs" | "scans" | "photos"
            | "photo" => {
                let kind: &'static str = match name.as_str() {
                    "raw_docx" | "raw_docs" => "raw_docx",
                    "photos" | "photo" => "photo",
                    "scanned_doc" | "scanned_docs" | "scan_doc" | "scan_docs" | "scans" => {
                        "scanned_doc"
                    }
                    _ => "guideline",
                };
                let filename = sanitize_filename(field.file_name(), "upload.bin");
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|e| AppError::BadRequest(format!("Failed reading file bytes: {e}")))?
                    .to_vec();
                if bytes.is_empty() {
                    continue;
                }
                let limit = max_files_for_kind(kind);
                let current_count = *kind_counts.get(kind).unwrap_or(&0);
                if current_count >= limit {
                    return Err(AppError::BadRequest(format!(
                        "Maksimal {limit} file untuk kategori {} per order.",
                        kind_display_label(kind)
                    )));
                }
                let (mime_type, ext) = validate_order_upload(&filename, &bytes, kind)?;
                kind_counts.insert(kind, current_count + 1);
                files.push(PendingOrderFile {
                    file_kind: kind.to_string(),
                    filename,
                    mime_type,
                    ext,
                    bytes,
                });
            }
            _ => {}
        }
    }

    let client_name = client_name.trim().to_string();
    let client_wa = client_wa.trim().to_string();
    let major = sanitize_order_meta(&major);
    let institution_name = sanitize_order_meta(&institution_name);
    if client_name.is_empty() {
        return Err(AppError::BadRequest("Nama klien wajib diisi".to_string()));
    }
    if client_wa.is_empty() {
        return Err(AppError::BadRequest(
            "Nomor WA klien wajib diisi".to_string(),
        ));
    }

    let deadline_at = normalize_deadline(&deadline_raw)?;

    Ok(ParsedOrderMultipart {
        client_name,
        client_wa,
        major,
        institution_name,
        report_type,
        package_type,
        deadline_at,
        raw_notes,
        guideline_text,
        files,
    })
}

fn bad_mp(e: axum::extract::multipart::MultipartError) -> AppError {
    AppError::BadRequest(format!("Invalid multipart text field: {e}"))
}

async fn create_order_internal(
    state: &AppState,
    multipart: Multipart,
    actor_type: &str,
    actor_id: &str,
    actor_label: &str,
) -> Result<OrderDetailDto, AppError> {
    let ParsedOrderMultipart {
        client_name,
        client_wa,
        major,
        institution_name,
        report_type,
        package_type,
        deadline_at,
        raw_notes,
        mut guideline_text,
        files: pending_files,
    } = parse_order_multipart(multipart).await?;

    let order_id = Uuid::now_v7().to_string();
    let order_code = generate_order_code();
    let now = Utc::now().to_rfc3339();

    let mut raw_docx_extracted = String::new();
    let mut photo_filenames = Vec::new();
    let mut has_raw_docx = false;
    let mut has_guideline_file = false;

    for f in &pending_files {
        match f.file_kind.as_str() {
            "raw_docx" => {
                has_raw_docx = true;
                let txt = extract_text_from_upload(&f.bytes, &f.filename, &f.mime_type);
                if !txt.trim().is_empty() {
                    if !raw_docx_extracted.is_empty() {
                        raw_docx_extracted.push_str("\n\n");
                    }
                    raw_docx_extracted.push_str(&txt);
                }
            }
            "guideline" => {
                has_guideline_file = true;
                let txt = extract_text_from_upload(&f.bytes, &f.filename, &f.mime_type);
                if !txt.trim().is_empty() {
                    if !guideline_text.trim().is_empty() {
                        guideline_text.push_str("\n\n");
                    }
                    guideline_text.push_str(&txt);
                }
            }
            "photo" => photo_filenames.push(f.filename.clone()),
            _ => {}
        }
    }

    // Upload files to storage
    let mut uploaded: Vec<(String, String, PendingOrderFile)> = Vec::new();
    for f in pending_files {
        let fid = Uuid::now_v7().to_string();
        let storage_key = format!("orders/{order_id}/{fid}.{}", f.ext);
        if let Err(err) = state
            .storage
            .put_object(&storage_key, f.bytes.clone(), &f.mime_type)
            .await
        {
            for (_, prev_key, _) in &uploaded {
                let _ = state.storage.delete_object(prev_key).await;
            }
            return Err(err);
        }
        uploaded.push((fid, storage_key, f));
    }

    let pricing = load_order_pricing_config(&state.pool).await?.config;

    // Run Agent 1 immediately so Inbox Permission receives quote & extracted guidelines
    let agent1 = run_agent1_guideline_and_quote(
        &state.config,
        &OrderAgentInput {
            order_code: &order_code,
            client_name: &client_name,
            client_wa: &client_wa,
            major: &major,
            institution_name: &institution_name,
            report_type,
            package_type,
            deadline_at: &deadline_at,
            raw_notes: &raw_notes,
            guideline_text: &guideline_text,
            raw_docx_extracted_text: &raw_docx_extracted,
            photo_filenames: &photo_filenames,
            has_raw_docx,
            has_guideline_file,
        },
        &pricing,
    )
    .await;

    let guideline_json =
        serde_json::to_string(&agent1.guideline).unwrap_or_else(|_| "{}".to_string());
    let quote_json = serde_json::to_string(&agent1.quote).unwrap_or_else(|_| "{}".to_string());

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO orders (id, order_code, client_name, client_wa, major, institution_name, \
         report_type, package_type, deadline_at, status, raw_notes, guideline_text, raw_docx_extracted_text, \
         extracted_guideline_json, quote_estimate_json, wa_reply_draft, created_by, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'intake_pending', ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&order_id)
    .bind(&order_code)
    .bind(&client_name)
    .bind(&client_wa)
    .bind(&major)
    .bind(&institution_name)
    .bind(report_type.as_str())
    .bind(package_type.as_str())
    .bind(&deadline_at)
    .bind(&raw_notes)
    .bind(&guideline_text)
    .bind(&raw_docx_extracted)
    .bind(&guideline_json)
    .bind(&quote_json)
    .bind(&agent1.wa_reply_draft)
    .bind(actor_label)
    .bind(&now)
    .bind(&now)
    .execute(&mut *tx)
    .await?;

    for (fid, key, f) in uploaded {
        sqlx::query(
            "INSERT INTO order_files (id, order_id, file_kind, storage_key, filename, mime_type, size_bytes, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&fid)
        .bind(&order_id)
        .bind(&f.file_kind)
        .bind(&key)
        .bind(&f.filename)
        .bind(&f.mime_type)
        .bind(f.bytes.len() as i64)
        .bind(&now)
        .execute(&mut *tx)
        .await?;
    }

    record_order_activity(
        &mut *tx,
        &order_id,
        actor_type,
        actor_id,
        actor_label,
        "created",
        json!({
            "order_code": order_code,
            "report_type": report_type.as_str(),
            "package_type": package_type.as_str(),
            "used_llm": agent1.used_llm
        }),
    )
    .await?;

    let mut quote_payload = permission_payload_for_quote(
        &order_code,
        &agent1.guideline,
        &agent1.quote,
        &agent1.wa_reply_draft,
    );
    if let Some(obj) = quote_payload.as_object_mut() {
        obj.insert("client_name".to_string(), json!(client_name));
        obj.insert("deadline_at".to_string(), json!(deadline_at));
        obj.insert("report_type".to_string(), json!(report_type.as_str()));
        obj.insert("package_type".to_string(), json!(package_type.as_str()));
        obj.insert(
            "generated_docx_filename".to_string(),
            serde_json::Value::Null,
        );
    }

    let perm_title = format!("Quote & Panduan: {order_code} ({client_name})");
    let perm_summary = format!(
        "Laporan {} ({}) • Margin {}-{}-{}-{} cm • Estimasi Rp {}",
        report_type.label(),
        package_type.label(),
        agent1.guideline.margin_cm.top,
        agent1.guideline.margin_cm.left,
        agent1.guideline.margin_cm.bottom,
        agent1.guideline.margin_cm.right,
        agent1.quote.total_price_idr
    );

    upsert_pending_permission(
        &mut tx,
        PermissionGateType::OrderQuote,
        "order",
        &order_id,
        &perm_title,
        &perm_summary,
        quote_payload.clone(),
        "agent:guideline-quote",
    )
    .await?;

    tx.commit().await?;

    crate::telegram::spawn_notify_permission(
        state.clone(),
        PermissionGateType::OrderQuote,
        "order".to_string(),
        order_id.clone(),
        perm_title,
        perm_summary,
        quote_payload,
        "agent:guideline-quote".to_string(),
    );

    fetch_order_detail(state, &order_id).await
}

// ---------- Public Client Intake & Read Order Endpoints ----------

pub fn normalize_phone_digits(raw: &str) -> String {
    let mut digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if let Some(rest) = digits.strip_prefix("00") {
        digits = rest.to_string();
    }
    if let Some(rest) = digits.strip_prefix("620") {
        format!("62{rest}")
    } else if let Some(rest) = digits.strip_prefix('0') {
        format!("62{rest}")
    } else if digits.starts_with('8') {
        format!("62{digits}")
    } else {
        digits
    }
}

fn mask_client_name(raw: &str) -> String {
    let masked: Vec<String> = raw
        .split_whitespace()
        .filter(|w| !w.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            let first = chars.next().unwrap_or('*');
            let rest_len = chars.count();
            if rest_len == 0 {
                format!("{first}*")
            } else {
                format!("{first}{}", "*".repeat(rest_len.min(6)))
            }
        })
        .collect();
    if masked.is_empty() {
        "Klien".to_string()
    } else {
        masked.join(" ")
    }
}

fn public_status_meta(status: OrderStatus) -> (&'static str, &'static str, u8) {
    match status {
        OrderStatus::IntakePending => (
            "Intake Pending",
            "Order sudah diterima dan sedang menunggu ekstraksi panduan serta estimasi biaya.",
            14,
        ),
        OrderStatus::Quoted => (
            "Estimasi Siap",
            "Panduan & estimasi harga sudah dicek. Tim kami akan konfirmasi via WhatsApp.",
            28,
        ),
        OrderStatus::OutlineApproval => (
            "Review Outline",
            "Kerangka BAB sedang ditinjau internal sebelum penyusunan dokumen.",
            42,
        ),
        OrderStatus::Drafting => (
            "Proses Penyusunan & Format",
            "Dokumen .docx sedang disusun dan dirapikan mengikuti panduan kampus/sekolah.",
            58,
        ),
        OrderStatus::QaReview => (
            "Audit Kualitas (QA)",
            "Dokumen sedang dicek kerapian margin, daftar isi, typo, dan kelengkapan data.",
            74,
        ),
        OrderStatus::ReadyToSend => (
            "Siap Dikirim",
            "Dokumen sudah lolos QA dan siap dikirimkan ke kamu melalui WhatsApp.",
            90,
        ),
        OrderStatus::CompletedAcc => (
            "Selesai (ACC)",
            "Order sudah selesai dan di-ACC. Terima kasih sudah mempercayakan ke diformat.id!",
            100,
        ),
    }
}

async fn public_read_order_inner(
    state: &AppState,
    headers: &HeaderMap,
    order_code: &str,
    raw_phone: Option<&str>,
) -> Result<Json<PublicOrderStatusResponse>, AppError> {
    let ip = crate::client_ip_from_headers(headers);
    if let Err(retry_after_secs) = state.intake_rate_limiter.check_window(
        "public_order_read",
        &ip,
        state.config.rate_limits.customer_order_read_max_requests,
        state.config.rate_limits.customer_order_read_window_secs,
    ) {
        return Err(AppError::TooManyRequestsRetry {
            message: format!(
                "Terlalu banyak permintaan cek order dari IP ini. Coba lagi dalam {retry_after_secs} detik."
            ),
            retry_after_secs,
        });
    }

    let normalized_phone = raw_phone
        .map(normalize_phone_digits)
        .filter(|s| s.len() >= 8)
        .ok_or_else(|| {
            AppError::BadRequest(
                "Nomor telepon / WhatsApp wajib diisi (minimal 8 digit) untuk verifikasi order."
                    .to_string(),
            )
        })?;

    let row: OrderRow = sqlx::query_as(
        "SELECT id, order_code, client_name, client_wa, major, institution_name, report_type, package_type, deadline_at, \
         status, raw_notes, guideline_text, raw_docx_extracted_text, extracted_guideline_json, \
         quote_estimate_json, wa_reply_draft, outline_json, draft_sections_json, \
         generated_docx_key, generated_docx_filename, generated_docx_size_bytes, qa_report_json, \
         flywheel_idea_id, created_by, created_at, updated_at, completed_at \
         FROM orders WHERE UPPER(order_code) = UPPER(?)",
    )
    .bind(order_code.trim())
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| {
        AppError::NotFound("Order tidak ditemukan atau nomor telepon tidak cocok.".to_string())
    })?;

    if normalize_phone_digits(&row.client_wa) != normalized_phone {
        return Err(AppError::NotFound(
            "Order tidak ditemukan atau nomor telepon tidak cocok.".to_string(),
        ));
    }

    let status = OrderStatus::from_db(&row.status);
    let (status_label, status_description, progress_percent) = public_status_meta(status);

    let quote: Option<QuoteEstimate> = row
        .quote_estimate_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());
    let outline_chapters: Vec<String> = row
        .outline_json
        .as_deref()
        .and_then(|s| serde_json::from_str::<Vec<OutlineChapter>>(s).ok())
        .map(|items| {
            items
                .into_iter()
                .map(|ch| {
                    if ch.title.trim().is_empty() {
                        format!("BAB {}", ch.number)
                    } else {
                        format!("BAB {} — {}", ch.number, ch.title.trim())
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let qa: Option<QaReport> = row
        .qa_report_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());

    Ok(Json(PublicOrderStatusResponse {
        order_code: row.order_code,
        client_name_masked: mask_client_name(&row.client_name),
        status,
        status_label: status_label.to_string(),
        status_description: status_description.to_string(),
        progress_percent,
        report_type: ReportType::from_db(&row.report_type),
        package_type: PackageType::from_db(&row.package_type),
        deadline_at: row.deadline_at,
        estimated_total_idr: quote.as_ref().map(|q| q.total_price_idr),
        urgency_level: quote.as_ref().map(|q| q.urgency_level.clone()),
        estimated_pages: quote.as_ref().map(|q| q.estimated_pages),
        outline_chapters,
        qa_score: qa.as_ref().map(|q| q.score),
        needs_client_confirmation_count: qa
            .as_ref()
            .map(|q| q.confirmation_markers.len())
            .unwrap_or(0),
        has_docx: row.generated_docx_key.is_some(),
        generated_docx_filename: row.generated_docx_filename,
        created_at: row.created_at,
        updated_at: row.updated_at,
        completed_at: row.completed_at,
    }))
}

#[derive(sqlx::FromRow)]
struct OrderPricingRow {
    paket_rapi_base_idr: i64,
    paket_lengkap_base_idr: i64,
    base_pages_included: i64,
    extra_page_step: i64,
    extra_page_fee_idr: i64,
    base_chapters_included: i64,
    extra_chapter_fee_idr: i64,
    express_max_hours: i64,
    express_multiplier: f64,
    priority_max_hours: i64,
    priority_multiplier: f64,
    rounding_unit_idr: i64,
    updated_by: Option<String>,
    updated_at: String,
}

pub(crate) async fn load_order_pricing_config(
    pool: &SqlitePool,
) -> Result<OrderPricingConfigResponse, AppError> {
    let row: Option<OrderPricingRow> = sqlx::query_as(
        "SELECT paket_rapi_base_idr, paket_lengkap_base_idr, base_pages_included, \
         extra_page_step, extra_page_fee_idr, base_chapters_included, extra_chapter_fee_idr, \
         express_max_hours, express_multiplier, priority_max_hours, priority_multiplier, \
         rounding_unit_idr, updated_by, updated_at \
         FROM order_pricing_settings WHERE id = 1",
    )
    .fetch_optional(pool)
    .await?;

    if let Some(r) = row {
        Ok(OrderPricingConfigResponse {
            config: OrderPricingConfig {
                paket_rapi_base_idr: r.paket_rapi_base_idr,
                paket_lengkap_base_idr: r.paket_lengkap_base_idr,
                base_pages_included: r.base_pages_included,
                extra_page_step: r.extra_page_step,
                extra_page_fee_idr: r.extra_page_fee_idr,
                base_chapters_included: r.base_chapters_included,
                extra_chapter_fee_idr: r.extra_chapter_fee_idr,
                express_max_hours: r.express_max_hours,
                express_multiplier: r.express_multiplier,
                priority_max_hours: r.priority_max_hours,
                priority_multiplier: r.priority_multiplier,
                rounding_unit_idr: r.rounding_unit_idr,
            },
            is_custom: true,
            updated_by: r.updated_by,
            updated_at: Some(r.updated_at),
        })
    } else {
        Ok(OrderPricingConfigResponse {
            config: OrderPricingConfig::default(),
            is_custom: false,
            updated_by: None,
            updated_at: None,
        })
    }
}

fn validate_pricing_config(cfg: &OrderPricingConfig) -> Result<(), AppError> {
    let check_idr = |name: &str, v: i64| -> Result<(), AppError> {
        if !(0..=100_000_000).contains(&v) {
            return Err(AppError::BadRequest(format!(
                "Nilai '{name}' harus di antara 0 sampai 100.000.000 IDR"
            )));
        }
        Ok(())
    };
    check_idr("paket_rapi_base_idr", cfg.paket_rapi_base_idr)?;
    check_idr("paket_lengkap_base_idr", cfg.paket_lengkap_base_idr)?;
    check_idr("extra_page_fee_idr", cfg.extra_page_fee_idr)?;
    check_idr("extra_chapter_fee_idr", cfg.extra_chapter_fee_idr)?;

    if !(1..=500).contains(&cfg.base_pages_included) {
        return Err(AppError::BadRequest(
            "Nilai 'base_pages_included' harus di antara 1 sampai 500".to_string(),
        ));
    }
    if !(1..=200).contains(&cfg.extra_page_step) {
        return Err(AppError::BadRequest(
            "Nilai 'extra_page_step' harus di antara 1 sampai 200".to_string(),
        ));
    }
    if !(1..=30).contains(&cfg.base_chapters_included) {
        return Err(AppError::BadRequest(
            "Nilai 'base_chapters_included' harus di antara 1 sampai 30".to_string(),
        ));
    }
    if !(1..=720).contains(&cfg.express_max_hours) {
        return Err(AppError::BadRequest(
            "Nilai 'express_max_hours' harus di antara 1 sampai 720 jam".to_string(),
        ));
    }
    if !(cfg.express_max_hours..=2160).contains(&cfg.priority_max_hours) {
        return Err(AppError::BadRequest(
            "Nilai 'priority_max_hours' harus >= 'express_max_hours' dan <= 2160 jam".to_string(),
        ));
    }
    if !cfg.express_multiplier.is_finite() || !(0.0..=5.0).contains(&cfg.express_multiplier) {
        return Err(AppError::BadRequest(
            "Nilai 'express_multiplier' harus di antara 0.0 sampai 5.0".to_string(),
        ));
    }
    if !cfg.priority_multiplier.is_finite() || !(0.0..=5.0).contains(&cfg.priority_multiplier) {
        return Err(AppError::BadRequest(
            "Nilai 'priority_multiplier' harus di antara 0.0 sampai 5.0".to_string(),
        ));
    }
    if !(1..=100_000).contains(&cfg.rounding_unit_idr) {
        return Err(AppError::BadRequest(
            "Nilai 'rounding_unit_idr' harus di antara 1 sampai 100.000".to_string(),
        ));
    }
    Ok(())
}

#[utoipa::path(
    get,
    path = "/api/v1/public/pricing",
    tag = "Public Intake",
    responses(
        (status = 200, description = "Current public starting price configuration", body = PublicPricingResponse)
    )
)]
pub async fn public_order_pricing(
    State(state): State<AppState>,
) -> Result<Json<PublicPricingResponse>, AppError> {
    let loaded = load_order_pricing_config(&state.pool).await?;
    let c = loaded.config;
    Ok(Json(PublicPricingResponse {
        paket_rapi_base_idr: c.paket_rapi_base_idr,
        paket_lengkap_base_idr: c.paket_lengkap_base_idr,
        base_pages_included: c.base_pages_included,
        extra_page_step: c.extra_page_step,
        extra_page_fee_idr: c.extra_page_fee_idr,
        base_chapters_included: c.base_chapters_included,
        extra_chapter_fee_idr: c.extra_chapter_fee_idr,
        express_max_hours: c.express_max_hours,
        express_multiplier: c.express_multiplier,
        priority_max_hours: c.priority_max_hours,
        priority_multiplier: c.priority_multiplier,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/orders/pricing-config",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Current global order pricing configuration", body = OrderPricingConfigResponse)
    )
)]
pub async fn get_order_pricing_config(
    State(state): State<AppState>,
    principal: Principal,
) -> Result<Json<OrderPricingConfigResponse>, AppError> {
    principal.require_scope(ApiScope::OrdersRead)?;
    Ok(Json(load_order_pricing_config(&state.pool).await?))
}

#[utoipa::path(
    put,
    path = "/api/v1/orders/pricing-config",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    request_body = UpdateOrderPricingConfigRequest,
    responses(
        (status = 200, description = "Global order pricing configuration updated", body = OrderPricingConfigResponse),
        (status = 403, description = "Admin only")
    )
)]
pub async fn update_order_pricing_config(
    State(state): State<AppState>,
    principal: Principal,
    Json(payload): Json<UpdateOrderPricingConfigRequest>,
) -> Result<Json<OrderPricingConfigResponse>, AppError> {
    principal.require_admin()?;
    if payload.reset_to_default.unwrap_or(false) {
        sqlx::query("DELETE FROM order_pricing_settings WHERE id = 1")
            .execute(&state.pool)
            .await?;
        return Ok(Json(OrderPricingConfigResponse {
            config: OrderPricingConfig::default(),
            is_custom: false,
            updated_by: None,
            updated_at: None,
        }));
    }

    let mut cfg = load_order_pricing_config(&state.pool).await?.config;
    if let Some(v) = payload.paket_rapi_base_idr {
        cfg.paket_rapi_base_idr = v;
    }
    if let Some(v) = payload.paket_lengkap_base_idr {
        cfg.paket_lengkap_base_idr = v;
    }
    if let Some(v) = payload.base_pages_included {
        cfg.base_pages_included = v;
    }
    if let Some(v) = payload.extra_page_step {
        cfg.extra_page_step = v;
    }
    if let Some(v) = payload.extra_page_fee_idr {
        cfg.extra_page_fee_idr = v;
    }
    if let Some(v) = payload.base_chapters_included {
        cfg.base_chapters_included = v;
    }
    if let Some(v) = payload.extra_chapter_fee_idr {
        cfg.extra_chapter_fee_idr = v;
    }
    if let Some(v) = payload.express_max_hours {
        cfg.express_max_hours = v;
    }
    if let Some(v) = payload.express_multiplier {
        cfg.express_multiplier = v;
    }
    if let Some(v) = payload.priority_max_hours {
        cfg.priority_max_hours = v;
    }
    if let Some(v) = payload.priority_multiplier {
        cfg.priority_multiplier = v;
    }
    if let Some(v) = payload.rounding_unit_idr {
        cfg.rounding_unit_idr = v;
    }

    validate_pricing_config(&cfg)?;

    let (_, _, actor_label) = principal.actor_tuple();
    let now = Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO order_pricing_settings ( \
            id, paket_rapi_base_idr, paket_lengkap_base_idr, base_pages_included, \
            extra_page_step, extra_page_fee_idr, base_chapters_included, extra_chapter_fee_idr, \
            express_max_hours, express_multiplier, priority_max_hours, priority_multiplier, \
            rounding_unit_idr, updated_by, updated_at \
         ) VALUES (1, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT(id) DO UPDATE SET \
            paket_rapi_base_idr = excluded.paket_rapi_base_idr, \
            paket_lengkap_base_idr = excluded.paket_lengkap_base_idr, \
            base_pages_included = excluded.base_pages_included, \
            extra_page_step = excluded.extra_page_step, \
            extra_page_fee_idr = excluded.extra_page_fee_idr, \
            base_chapters_included = excluded.base_chapters_included, \
            extra_chapter_fee_idr = excluded.extra_chapter_fee_idr, \
            express_max_hours = excluded.express_max_hours, \
            express_multiplier = excluded.express_multiplier, \
            priority_max_hours = excluded.priority_max_hours, \
            priority_multiplier = excluded.priority_multiplier, \
            rounding_unit_idr = excluded.rounding_unit_idr, \
            updated_by = excluded.updated_by, \
            updated_at = excluded.updated_at",
    )
    .bind(cfg.paket_rapi_base_idr)
    .bind(cfg.paket_lengkap_base_idr)
    .bind(cfg.base_pages_included)
    .bind(cfg.extra_page_step)
    .bind(cfg.extra_page_fee_idr)
    .bind(cfg.base_chapters_included)
    .bind(cfg.extra_chapter_fee_idr)
    .bind(cfg.express_max_hours)
    .bind(cfg.express_multiplier)
    .bind(cfg.priority_max_hours)
    .bind(cfg.priority_multiplier)
    .bind(cfg.rounding_unit_idr)
    .bind(&actor_label)
    .bind(&now)
    .execute(&state.pool)
    .await?;

    Ok(Json(OrderPricingConfigResponse {
        config: cfg,
        is_custom: true,
        updated_by: Some(actor_label),
        updated_at: Some(now),
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/public/orders",
    tag = "Public Intake",
    responses(
        (status = 201, description = "Order submitted publicly", body = PublicOrderCreateResponse),
        (status = 429, description = "Rate limit exceeded")
    )
)]
pub async fn public_create_order(
    State(state): State<AppState>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Result<(StatusCode, Json<PublicOrderCreateResponse>), AppError> {
    let ip = crate::client_ip_from_headers(&headers);
    if let Err(retry_after_secs) = state.intake_rate_limiter.check_window(
        "intake",
        &ip,
        state.config.public_intake_rate_limit_per_hour,
        3600,
    ) {
        return Err(AppError::TooManyRequestsRetry {
            message: format!(
                "Terlalu banyak pengiriman order dari alamat IP ini. Silakan coba lagi dalam {retry_after_secs} detik."
            ),
            retry_after_secs,
        });
    }

    let detail =
        create_order_internal(&state, multipart, "public", &ip, "client:public-intake").await?;

    Ok((
        StatusCode::CREATED,
        Json(PublicOrderCreateResponse {
            order_code: detail.order.order_code,
            status: detail.order.status,
            report_type: detail.order.report_type,
            package_type: detail.order.package_type,
            deadline_at: detail.order.deadline_at,
            estimated_total_idr: detail.order.quote_estimate.as_ref().map(|q| q.total_price_idr),
            urgency_level: detail.order.quote_estimate.as_ref().map(|q| q.urgency_level.clone()),
            message: "Order diterima! Tim diformat.id sedang mengecek panduan dan segera menghubungimu lewat WhatsApp.".to_string(),
        }),
    ))
}

#[utoipa::path(
    get,
    path = "/api/v1/public/orders/{order_code}",
    tag = "Public Intake",
    params(
        ("order_code" = String, Path, description = "Order tracking code (e.g. DF-261227-AB12)"),
        PublicOrderStatusQuery
    ),
    responses(
        (status = 200, description = "Customer-verified non-PII order status", body = PublicOrderStatusResponse),
        (status = 400, description = "Missing or invalid phone number"),
        (status = 404, description = "Order not found or phone mismatch"),
        (status = 429, description = "Too many order read requests")
    )
)]
pub async fn public_order_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(order_code): Path<String>,
    Query(query): Query<PublicOrderStatusQuery>,
) -> Result<Json<PublicOrderStatusResponse>, AppError> {
    let raw_phone = query.phone.or(query.whatsapp).or(query.client_wa);
    public_read_order_inner(&state, &headers, &order_code, raw_phone.as_deref()).await
}

#[utoipa::path(
    post,
    path = "/api/v1/public/orders/{order_code}",
    tag = "Public Intake",
    params(("order_code" = String, Path, description = "Order tracking code (e.g. DF-261227-AB12)")),
    request_body = PublicOrderReadRequest,
    responses(
        (status = 200, description = "Customer-verified non-PII order status", body = PublicOrderStatusResponse),
        (status = 400, description = "Missing or invalid phone number"),
        (status = 404, description = "Order not found or phone mismatch"),
        (status = 429, description = "Too many order read requests")
    )
)]
pub async fn public_order_read(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(order_code): Path<String>,
    Json(payload): Json<PublicOrderReadRequest>,
) -> Result<Json<PublicOrderStatusResponse>, AppError> {
    public_read_order_inner(&state, &headers, &order_code, Some(payload.phone.as_str())).await
}

// ---------- Authenticated Admin / Agent Orders Endpoints ----------

#[utoipa::path(
    get,
    path = "/api/v1/orders/stats",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Order pipeline stats", body = OrderStatsResponse)
    )
)]
pub async fn get_order_stats(
    State(state): State<AppState>,
    principal: Principal,
) -> Result<Json<OrderStatsResponse>, AppError> {
    principal.require_scope(ApiScope::OrdersRead)?;

    let rows: Vec<(String, i64)> =
        sqlx::query_as("SELECT status, COUNT(*) FROM orders GROUP BY status")
            .fetch_all(&state.pool)
            .await?;

    let mut counts = OrderStatusCounts {
        intake_pending: 0,
        quoted: 0,
        outline_approval: 0,
        drafting: 0,
        qa_review: 0,
        ready_to_send: 0,
        completed_acc: 0,
    };
    let mut total_orders = 0i64;
    for (st, c) in rows {
        total_orders += c;
        match st.as_str() {
            "intake_pending" => counts.intake_pending = c,
            "quoted" => counts.quoted = c,
            "outline_approval" => counts.outline_approval = c,
            "drafting" => counts.drafting = c,
            "qa_review" => counts.qa_review = c,
            "ready_to_send" => counts.ready_to_send = c,
            "completed_acc" => counts.completed_acc = c,
            _ => {}
        }
    }

    let due_cutoff = (Utc::now() + Duration::hours(48)).to_rfc3339();
    let (due_soon_count,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM orders WHERE status != 'completed_acc' AND deadline_at <= ?",
    )
    .bind(&due_cutoff)
    .fetch_one(&state.pool)
    .await?;

    let completed_quotes: Vec<(Option<String>,)> =
        sqlx::query_as("SELECT quote_estimate_json FROM orders WHERE status = 'completed_acc'")
            .fetch_all(&state.pool)
            .await?;
    let mut completed_revenue_idr = 0i64;
    for (q_opt,) in completed_quotes {
        if let Some(q_json) = q_opt {
            if let Ok(q) = serde_json::from_str::<QuoteEstimate>(&q_json) {
                completed_revenue_idr += q.total_price_idr;
            }
        }
    }

    Ok(Json(OrderStatsResponse {
        total_orders,
        due_soon_count,
        completed_revenue_idr,
        by_status: counts,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/orders",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    params(ListOrdersQuery),
    responses(
        (status = 200, description = "Paginated list of orders", body = OrderListResponse)
    )
)]
pub async fn list_orders(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<ListOrdersQuery>,
) -> Result<Json<OrderListResponse>, AppError> {
    principal.require_scope(ApiScope::OrdersRead)?;

    let limit = query.limit.unwrap_or(50).clamp(1, 100);
    let offset = query.offset.unwrap_or(0).max(0);

    let status = query
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
        .map(str::to_lowercase);
    let report_type = query
        .report_type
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

    let apply_filters = |qb: &mut QueryBuilder<Sqlite>| {
        qb.push(" WHERE 1=1");
        if let Some(ref st) = status {
            if st == "active" {
                qb.push(" AND status != 'completed_acc'");
            } else if st.contains(',') {
                let parts: Vec<&str> = st
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect();
                if !parts.is_empty() {
                    qb.push(" AND status IN (");
                    let mut sep = qb.separated(", ");
                    for p in parts {
                        sep.push_bind(p.to_string());
                    }
                    sep.push_unseparated(")");
                }
            } else {
                qb.push(" AND status = ").push_bind(st.clone());
            }
        }
        if let Some(ref rt) = report_type {
            qb.push(" AND report_type = ").push_bind(rt.clone());
        }
        if let Some(ref pat) = search {
            qb.push(" AND (LOWER(client_name) LIKE ")
                .push_bind(pat.clone())
                .push(" OR LOWER(order_code) LIKE ")
                .push_bind(pat.clone())
                .push(" OR LOWER(client_wa) LIKE ")
                .push_bind(pat.clone())
                .push(" OR LOWER(major) LIKE ")
                .push_bind(pat.clone())
                .push(" OR LOWER(institution_name) LIKE ")
                .push_bind(pat.clone())
                .push(")");
        }
    };

    let mut count_qb: QueryBuilder<Sqlite> = QueryBuilder::new("SELECT COUNT(*) FROM orders");
    apply_filters(&mut count_qb);
    let (total,): (i64,) = count_qb.build_query_as().fetch_one(&state.pool).await?;

    let mut data_qb: QueryBuilder<Sqlite> = QueryBuilder::new(
        "SELECT id, order_code, client_name, client_wa, major, institution_name, report_type, package_type, deadline_at, \
         status, raw_notes, guideline_text, raw_docx_extracted_text, extracted_guideline_json, \
         quote_estimate_json, wa_reply_draft, outline_json, draft_sections_json, \
         generated_docx_key, generated_docx_filename, generated_docx_size_bytes, qa_report_json, \
         flywheel_idea_id, created_by, created_at, updated_at, completed_at FROM orders",
    );
    apply_filters(&mut data_qb);

    match query.sort.as_deref() {
        Some("deadline_asc") => data_qb.push(" ORDER BY deadline_at ASC"),
        Some("updated_desc") => data_qb.push(" ORDER BY updated_at DESC"),
        _ => data_qb.push(" ORDER BY created_at DESC"),
    };
    data_qb
        .push(" LIMIT ")
        .push_bind(limit)
        .push(" OFFSET ")
        .push_bind(offset);

    let rows: Vec<OrderRow> = data_qb.build_query_as().fetch_all(&state.pool).await?;
    let ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
    let mut files_map = fetch_order_files_map(&state, &ids).await?;

    let items = rows
        .into_iter()
        .map(|row| {
            let files = files_map.remove(&row.id).unwrap_or_default();
            order_row_to_dto(row, files)
        })
        .collect();

    Ok(Json(OrderListResponse {
        items,
        total,
        limit,
        offset,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/orders",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Order created by admin/agent", body = OrderDetailDto)
    )
)]
pub async fn create_order(
    State(state): State<AppState>,
    principal: Principal,
    multipart: Multipart,
) -> Result<(StatusCode, Json<OrderDetailDto>), AppError> {
    principal.require_scope(ApiScope::OrdersWrite)?;
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();
    let detail =
        create_order_internal(&state, multipart, actor_type, &actor_id, &actor_label).await?;
    Ok((StatusCode::CREATED, Json(detail)))
}

#[utoipa::path(
    get,
    path = "/api/v1/orders/{id}",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Order ID")),
    responses(
        (status = 200, description = "Order detail", body = OrderDetailDto),
        (status = 404, description = "Not found")
    )
)]
pub async fn get_order(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<OrderDetailDto>, AppError> {
    principal.require_scope(ApiScope::OrdersRead)?;
    Ok(Json(fetch_order_detail(&state, &id).await?))
}

#[utoipa::path(
    patch,
    path = "/api/v1/orders/{id}",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Order ID")),
    request_body = UpdateOrderRequest,
    responses(
        (status = 200, description = "Order updated", body = OrderDetailDto),
        (status = 404, description = "Not found")
    )
)]
pub async fn update_order(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    Json(payload): Json<UpdateOrderRequest>,
) -> Result<Json<OrderDetailDto>, AppError> {
    principal.require_scope(ApiScope::OrdersWrite)?;
    let existing = fetch_order_row(&state, &id).await?;
    let existing_snapshot = existing.clone();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let client_name = payload.client_name.unwrap_or(existing.client_name);
    let client_wa = payload.client_wa.unwrap_or(existing.client_wa);
    let major = payload
        .major
        .as_deref()
        .map(sanitize_order_meta)
        .unwrap_or(existing.major);
    let institution_name = payload
        .institution_name
        .as_deref()
        .map(sanitize_order_meta)
        .unwrap_or(existing.institution_name);
    let report_type = payload
        .report_type
        .map(|r| r.as_str().to_string())
        .unwrap_or(existing.report_type);
    let package_type = payload
        .package_type
        .map(|p| p.as_str().to_string())
        .unwrap_or(existing.package_type);
    let deadline_at = match payload.deadline_at {
        Some(raw) => normalize_deadline(&raw)?,
        None => existing.deadline_at,
    };
    let old_status = existing.status;
    let new_status = payload
        .status
        .map(|s| s.as_str().to_string())
        .unwrap_or_else(|| old_status.clone());
    if old_status != new_status {
        principal.require_admin()?;
    }
    let raw_notes = payload.raw_notes.unwrap_or(existing.raw_notes);
    let guideline_text = payload.guideline_text.unwrap_or(existing.guideline_text);
    let source_changed = raw_notes != existing_snapshot.raw_notes
        || guideline_text != existing_snapshot.guideline_text;
    let extracted_guideline_json = payload
        .extracted_guideline
        .as_ref()
        .map(|g| serde_json::to_string(g).unwrap_or_else(|_| "{}".to_string()))
        .or(existing.extracted_guideline_json);

    let old_quote: Option<QuoteEstimate> = existing
        .quote_estimate_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());
    let old_quote_total = old_quote.as_ref().map(|q| q.total_price_idr);

    if let Some(ref q) = payload.quote_estimate {
        if q.total_price_idr < 0 {
            return Err(AppError::BadRequest(
                "Total harga quote tidak boleh negatif.".to_string(),
            ));
        }
        if q.estimated_pages < 1 {
            return Err(AppError::BadRequest(
                "Estimasi halaman minimal 1.".to_string(),
            ));
        }
        if q.breakdown.iter().any(|item| item.label.trim().is_empty()) {
            return Err(AppError::BadRequest(
                "Label rincian biaya quote tidak boleh kosong.".to_string(),
            ));
        }
    }

    let quote_changed = payload
        .quote_estimate
        .as_ref()
        .map(|q| {
            Some(q.total_price_idr) != old_quote_total
                || existing
                    .quote_estimate_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<QuoteEstimate>(s).ok())
                    .map(|old| serde_json::to_string(&old).ok())
                    != Some(serde_json::to_string(q).ok())
        })
        .unwrap_or(false);

    let effective_quote: Option<QuoteEstimate> = payload.quote_estimate.clone().or(old_quote);
    let quote_estimate_json = payload
        .quote_estimate
        .as_ref()
        .map(|q| serde_json::to_string(q).unwrap_or_else(|_| "{}".to_string()))
        .or(existing.quote_estimate_json);

    let outline_json = payload
        .outline
        .as_ref()
        .map(|o| serde_json::to_string(o).unwrap_or_else(|_| "[]".to_string()))
        .or(existing.outline_json);

    let effective_guideline: Option<ExtractedGuideline> =
        payload.extracted_guideline.clone().or_else(|| {
            extracted_guideline_json
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok())
        });
    let effective_outline: Vec<OutlineChapter> = payload
        .outline
        .clone()
        .or_else(|| {
            outline_json
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok())
        })
        .unwrap_or_default();

    let wa_reply_draft = if payload.wa_reply_draft.is_some() {
        payload.wa_reply_draft
    } else if payload.sync_wa_reply_draft.unwrap_or(false) {
        if let (Some(ref g), Some(ref q)) = (&effective_guideline, &effective_quote) {
            let ctx = WaDraftContext {
                order_code: &existing.order_code,
                client_name: &client_name,
                report_type: ReportType::from_db(&report_type),
                package_type: PackageType::from_db(&package_type),
            };
            let extra_missing = collect_outline_confirmation_items(&effective_outline);
            Some(compose_wa_reply_draft_from_ctx(&ctx, g, q, &extra_missing))
        } else {
            existing.wa_reply_draft
        }
    } else {
        existing.wa_reply_draft
    };

    let now = Utc::now().to_rfc3339();
    let completed_at = if new_status == "completed_acc" {
        existing.completed_at.or_else(|| Some(now.clone()))
    } else {
        None
    };

    let mut tx = state.pool.begin().await?;
    if source_changed
        && (existing_snapshot.generated_docx_key.is_some()
            || existing_snapshot.qa_report_json.is_some())
    {
        archive_order_revision(
            &mut tx,
            &existing_snapshot,
            "source_updated",
            Some("Arsip otomatis sebelum catatan mentah / panduan diperbarui"),
            &actor_label,
            true,
        )
        .await?;
    }
    sqlx::query(
        "UPDATE orders SET client_name = ?, client_wa = ?, major = ?, institution_name = ?, \
         report_type = ?, package_type = ?, deadline_at = ?, status = ?, raw_notes = ?, \
         guideline_text = ?, extracted_guideline_json = ?, quote_estimate_json = ?, \
         wa_reply_draft = ?, outline_json = ?, updated_at = ?, completed_at = ? WHERE id = ?",
    )
    .bind(&client_name)
    .bind(&client_wa)
    .bind(&major)
    .bind(&institution_name)
    .bind(&report_type)
    .bind(&package_type)
    .bind(&deadline_at)
    .bind(&new_status)
    .bind(&raw_notes)
    .bind(&guideline_text)
    .bind(&extracted_guideline_json)
    .bind(&quote_estimate_json)
    .bind(&wa_reply_draft)
    .bind(&outline_json)
    .bind(&now)
    .bind(&completed_at)
    .bind(&id)
    .execute(&mut *tx)
    .await?;

    if quote_changed {
        if let Some(ref new_q) = effective_quote {
            record_order_activity(
                &mut *tx,
                &id,
                actor_type,
                &actor_id,
                &actor_label,
                "quote_updated",
                json!({
                    "old_total_idr": old_quote_total,
                    "new_total_idr": new_q.total_price_idr,
                    "rationale": new_q.rationale,
                }),
            )
            .await?;

            if let Some(ref g) = effective_guideline {
                let mut quote_payload = permission_payload_for_quote(
                    &existing.order_code,
                    g,
                    new_q,
                    wa_reply_draft.as_deref().unwrap_or(""),
                );
                if let Some(obj) = quote_payload.as_object_mut() {
                    obj.insert("client_name".to_string(), json!(client_name));
                    obj.insert("deadline_at".to_string(), json!(deadline_at));
                    obj.insert("report_type".to_string(), json!(report_type));
                    obj.insert("package_type".to_string(), json!(package_type));
                    obj.insert(
                        "generated_docx_filename".to_string(),
                        json!(existing.generated_docx_filename),
                    );
                }
                let perm_summary = format!(
                    "Laporan {} ({}) • Margin {}-{}-{}-{} cm • Estimasi Rp {}",
                    ReportType::from_db(&report_type).label(),
                    PackageType::from_db(&package_type).label(),
                    g.margin_cm.top,
                    g.margin_cm.left,
                    g.margin_cm.bottom,
                    g.margin_cm.right,
                    new_q.total_price_idr
                );
                let payload_str =
                    serde_json::to_string(&quote_payload).unwrap_or_else(|_| "{}".to_string());
                sqlx::query(
                    "UPDATE permission_requests SET summary = ?, payload_json = ? \
                     WHERE entity_type = 'order' AND entity_id = ? \
                     AND gate_type = 'order_quote' AND status = 'pending'",
                )
                .bind(&perm_summary)
                .bind(&payload_str)
                .bind(&id)
                .execute(&mut *tx)
                .await?;
            }
        }
    }

    if old_status != new_status {
        record_order_activity(
            &mut *tx,
            &id,
            actor_type,
            &actor_id,
            &actor_label,
            "status_changed",
            json!({ "from": old_status, "to": new_status }),
        )
        .await?;

        // Keep Inbox Permission synced across all passed stages when changed directly
        if matches!(
            new_status.as_str(),
            "quoted"
                | "outline_approval"
                | "drafting"
                | "qa_review"
                | "ready_to_send"
                | "completed_acc"
        ) {
            auto_resolve_pending_permissions(
                &mut *tx,
                "order",
                &id,
                PermissionGateType::OrderQuote,
                PermissionStatus::Approved,
                &actor_label,
                Some("Approved directly from Order page"),
            )
            .await?;
        }
        if matches!(
            new_status.as_str(),
            "drafting" | "qa_review" | "ready_to_send" | "completed_acc"
        ) {
            auto_resolve_pending_permissions(
                &mut *tx,
                "order",
                &id,
                PermissionGateType::OrderOutline,
                PermissionStatus::Approved,
                &actor_label,
                Some("Approved directly from Order page"),
            )
            .await?;
        }
        if matches!(new_status.as_str(), "ready_to_send" | "completed_acc") {
            auto_resolve_pending_permissions(
                &mut *tx,
                "order",
                &id,
                PermissionGateType::OrderQa,
                PermissionStatus::Approved,
                &actor_label,
                Some("Approved directly from Order page"),
            )
            .await?;
        }
    } else if !quote_changed {
        record_order_activity(
            &mut *tx,
            &id,
            actor_type,
            &actor_id,
            &actor_label,
            "updated",
            json!({ "status": new_status }),
        )
        .await?;
    }

    tx.commit().await?;

    Ok(Json(fetch_order_detail(&state, &id).await?))
}

#[utoipa::path(
    delete,
    path = "/api/v1/orders/{id}",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Order ID")),
    responses(
        (status = 204, description = "Order and files deleted"),
        (status = 404, description = "Not found")
    )
)]
pub async fn delete_order(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    principal.require_scope(ApiScope::OrdersWrite)?;
    let row = fetch_order_row(&state, &id).await?;

    let keys: Vec<(String,)> =
        sqlx::query_as("SELECT storage_key FROM order_files WHERE order_id = ?")
            .bind(&id)
            .fetch_all(&state.pool)
            .await?;

    for (key,) in keys {
        let _ = state.storage.delete_object(&key).await;
    }
    if let Some(docx_key) = row.generated_docx_key {
        let _ = state.storage.delete_object(&docx_key).await;
    }

    let rev_rows: Vec<(Option<String>, String)> = sqlx::query_as(
        "SELECT generated_docx_key, qa_preview_files_json FROM order_revisions WHERE order_id = ?",
    )
    .bind(&id)
    .fetch_all(&state.pool)
    .await?;
    for (rev_docx_key, preview_json) in rev_rows {
        if let Some(key) = rev_docx_key {
            let _ = state.storage.delete_object(&key).await;
        }
        let previews: Vec<StoredRevisionPreview> =
            serde_json::from_str(&preview_json).unwrap_or_default();
        for p in previews {
            let _ = state.storage.delete_object(&p.storage_key).await;
        }
    }

    sqlx::query("DELETE FROM permission_requests WHERE entity_type = 'order' AND entity_id = ?")
        .bind(&id)
        .execute(&state.pool)
        .await?;
    sqlx::query("DELETE FROM orders WHERE id = ?")
        .bind(&id)
        .execute(&state.pool)
        .await?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/api/v1/orders/{id}/files",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Order ID")),
    responses(
        (status = 200, description = "Files uploaded to order", body = OrderDetailDto)
    )
)]
pub async fn add_order_files(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<Json<OrderDetailDto>, AppError> {
    principal.require_scope(ApiScope::OrdersWrite)?;
    let row = fetch_order_row(&state, &id).await?;
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let existing_rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT file_kind, COUNT(*) FROM order_files \
         WHERE order_id = ? AND file_kind != 'qa_preview' GROUP BY file_kind",
    )
    .bind(&id)
    .fetch_all(&state.pool)
    .await?;
    let mut existing_counts: HashMap<String, usize> = existing_rows
        .into_iter()
        .map(|(k, c)| (k, c.max(0) as usize))
        .collect();

    struct PendingUpload {
        kind: &'static str,
        filename: String,
        bytes: Vec<u8>,
        mime_type: String,
        ext: String,
        extracted_text: String,
    }

    let mut pending: Vec<PendingUpload> = Vec::new();
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Failed reading multipart field: {e}")))?
    {
        let name = field.name().unwrap_or("").to_string();
        let kind: &'static str = match name.as_str() {
            "raw_docx" | "raw_docs" => "raw_docx",
            "photos" | "photo" => "photo",
            "scanned_doc" | "scanned_docs" | "scan_doc" | "scan_docs" | "scans" => "scanned_doc",
            "guideline_file" | "guideline" | "guidelines" => "guideline",
            _ => continue,
        };
        let filename = sanitize_filename(field.file_name(), "upload.bin");
        let bytes = field
            .bytes()
            .await
            .map_err(|e| AppError::BadRequest(format!("Failed reading bytes: {e}")))?
            .to_vec();
        if bytes.is_empty() {
            continue;
        }
        let limit = max_files_for_kind(kind);
        let current_count = *existing_counts.get(kind).unwrap_or(&0);
        if current_count >= limit {
            return Err(AppError::BadRequest(format!(
                "Maksimal {limit} file untuk kategori {} per order.",
                kind_display_label(kind)
            )));
        }
        let (mime_type, ext) = validate_order_upload(&filename, &bytes, kind)?;
        existing_counts.insert(kind.to_string(), current_count + 1);
        let extracted_text = if kind == "raw_docx" || kind == "guideline" {
            extract_text_from_upload(&bytes, &filename, &mime_type)
        } else {
            String::new()
        };
        pending.push(PendingUpload {
            kind,
            filename,
            bytes,
            mime_type,
            ext,
            extracted_text,
        });
    }

    if pending.is_empty() {
        return Ok(Json(fetch_order_detail(&state, &id).await?));
    }

    let raw_docx_changed = pending.iter().any(|u| u.kind == "raw_docx");
    let mut guideline_append = String::new();
    for u in &pending {
        if u.kind == "guideline" {
            let trimmed = u.extracted_text.trim();
            if !trimmed.is_empty() {
                guideline_append.push_str(&format!("\n\n{trimmed}"));
            }
        }
    }

    // Read existing raw_docx texts before opening the SQLite write transaction.
    let mut raw_docx_chunks: Vec<String> = Vec::new();
    if raw_docx_changed {
        let existing_raw_docs: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT storage_key, filename, mime_type FROM order_files \
             WHERE order_id = ? AND file_kind = 'raw_docx' ORDER BY created_at ASC",
        )
        .bind(&id)
        .fetch_all(&state.pool)
        .await?;
        for (storage_key, filename, mime_type) in existing_raw_docs {
            if let Ok(existing_bytes) = state.storage.get_object(&storage_key).await {
                let txt = extract_text_from_upload(&existing_bytes, &filename, &mime_type);
                let trimmed = txt.trim();
                if !trimmed.is_empty() {
                    raw_docx_chunks.push(trimmed.to_string());
                }
            }
        }
        for u in &pending {
            if u.kind == "raw_docx" {
                let trimmed = u.extracted_text.trim();
                if !trimmed.is_empty() {
                    raw_docx_chunks.push(trimmed.to_string());
                }
            }
        }
    }

    let mut uploaded: Vec<(String, String, &PendingUpload)> = Vec::with_capacity(pending.len());
    for u in &pending {
        let fid = Uuid::now_v7().to_string();
        let storage_key = format!("orders/{id}/{fid}.{}", u.ext);
        if let Err(err) = state
            .storage
            .put_object(&storage_key, u.bytes.clone(), &u.mime_type)
            .await
        {
            for (_, key, _) in &uploaded {
                let _ = state.storage.delete_object(key).await;
            }
            return Err(err);
        }
        uploaded.push((fid, storage_key, u));
    }

    let now = Utc::now().to_rfc3339();
    let db_res: Result<(), AppError> = async {
        let mut tx = state.pool.begin().await?;
        for (fid, storage_key, u) in &uploaded {
            sqlx::query(
                "INSERT INTO order_files (id, order_id, file_kind, storage_key, filename, mime_type, size_bytes, created_at) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(fid)
            .bind(&id)
            .bind(u.kind)
            .bind(storage_key)
            .bind(&u.filename)
            .bind(&u.mime_type)
            .bind(u.bytes.len() as i64)
            .bind(&now)
            .execute(&mut *tx)
            .await?;
        }

        if raw_docx_changed && !guideline_append.is_empty() {
            let joined_raw = raw_docx_chunks.join("\n\n");
            let next_guide = format!("{}{}", row.guideline_text, guideline_append);
            sqlx::query(
                "UPDATE orders SET raw_docx_extracted_text = ?, guideline_text = ?, updated_at = ? WHERE id = ?",
            )
            .bind(&joined_raw)
            .bind(next_guide.trim())
            .bind(&now)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        } else if raw_docx_changed {
            let joined_raw = raw_docx_chunks.join("\n\n");
            sqlx::query(
                "UPDATE orders SET raw_docx_extracted_text = ?, updated_at = ? WHERE id = ?",
            )
            .bind(&joined_raw)
            .bind(&now)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        } else if !guideline_append.is_empty() {
            let next_guide = format!("{}{}", row.guideline_text, guideline_append);
            sqlx::query("UPDATE orders SET guideline_text = ?, updated_at = ? WHERE id = ?")
                .bind(next_guide.trim())
                .bind(&now)
                .bind(&id)
                .execute(&mut *tx)
                .await?;
        } else {
            sqlx::query("UPDATE orders SET updated_at = ? WHERE id = ?")
                .bind(&now)
                .bind(&id)
                .execute(&mut *tx)
                .await?;
        }

        record_order_activity(
            &mut *tx,
            &id,
            actor_type,
            &actor_id,
            &actor_label,
            "files_added",
            json!({ "added_count": uploaded.len() }),
        )
        .await?;

        tx.commit().await?;
        Ok(())
    }
    .await;

    if let Err(err) = db_res {
        for (_, key, _) in &uploaded {
            let _ = state.storage.delete_object(key).await;
        }
        return Err(err);
    }

    Ok(Json(fetch_order_detail(&state, &id).await?))
}

// ---------- Agent 1: Guideline Extractor & Quote Co-pilot ----------

#[utoipa::path(
    post,
    path = "/api/v1/orders/{id}/agents/extract-quote",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Order ID")),
    responses(
        (status = 200, description = "Agent 1 executed and queued in Inbox Permission", body = OrderDetailDto)
    )
)]
pub async fn run_extract_quote(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<OrderDetailDto>, AppError> {
    principal.require_scope(ApiScope::OrdersWrite)?;
    let row = fetch_order_row(&state, &id).await?;
    let current_status = OrderStatus::from_db(&row.status);
    if !matches!(
        current_status,
        OrderStatus::IntakePending | OrderStatus::Quoted
    ) {
        return Err(AppError::Conflict(format!(
            "Agent 1 (Extract & Quote) hanya bisa dijalankan pada status 'intake_pending' atau 'quoted' (saat ini '{}')",
            current_status.as_str()
        )));
    }
    let files: Vec<OrderFileRow> = sqlx::query_as(
        "SELECT id, order_id, file_kind, storage_key, filename, mime_type, size_bytes, created_at \
         FROM order_files WHERE order_id = ?",
    )
    .bind(&id)
    .fetch_all(&state.pool)
    .await?;

    let photo_filenames: Vec<String> = files
        .iter()
        .filter(|f| f.file_kind == "photo")
        .map(|f| f.filename.clone())
        .collect();
    let has_raw_docx = files.iter().any(|f| f.file_kind == "raw_docx");
    let has_guideline_file = files.iter().any(|f| f.file_kind == "guideline");

    let pricing = load_order_pricing_config(&state.pool).await?.config;

    let agent1 = run_agent1_guideline_and_quote(
        &state.config,
        &OrderAgentInput {
            order_code: &row.order_code,
            client_name: &row.client_name,
            client_wa: &row.client_wa,
            major: &row.major,
            institution_name: &row.institution_name,
            report_type: ReportType::from_db(&row.report_type),
            package_type: PackageType::from_db(&row.package_type),
            deadline_at: &row.deadline_at,
            raw_notes: &row.raw_notes,
            guideline_text: &row.guideline_text,
            raw_docx_extracted_text: &row.raw_docx_extracted_text,
            photo_filenames: &photo_filenames,
            has_raw_docx,
            has_guideline_file,
        },
        &pricing,
    )
    .await;

    let guideline_json =
        serde_json::to_string(&agent1.guideline).unwrap_or_else(|_| "{}".to_string());
    let quote_json = serde_json::to_string(&agent1.quote).unwrap_or_else(|_| "{}".to_string());
    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE orders SET extracted_guideline_json = ?, quote_estimate_json = ?, wa_reply_draft = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(&guideline_json)
    .bind(&quote_json)
    .bind(&agent1.wa_reply_draft)
    .bind(&now)
    .bind(&id)
    .execute(&mut *tx)
    .await?;

    let mut quote_payload = permission_payload_for_quote(
        &row.order_code,
        &agent1.guideline,
        &agent1.quote,
        &agent1.wa_reply_draft,
    );
    if let Some(obj) = quote_payload.as_object_mut() {
        obj.insert("client_name".to_string(), json!(row.client_name));
        obj.insert("deadline_at".to_string(), json!(row.deadline_at));
        obj.insert("report_type".to_string(), json!(row.report_type));
        obj.insert("package_type".to_string(), json!(row.package_type));
        obj.insert(
            "generated_docx_filename".to_string(),
            json!(row.generated_docx_filename),
        );
    }

    let perm_title = format!("Quote & Panduan: {} ({})", row.order_code, row.client_name);
    let perm_summary = format!(
        "Margin {}-{}-{}-{} cm • Estimasi Rp {} ({})",
        agent1.guideline.margin_cm.top,
        agent1.guideline.margin_cm.left,
        agent1.guideline.margin_cm.bottom,
        agent1.guideline.margin_cm.right,
        agent1.quote.total_price_idr,
        agent1.quote.urgency_level
    );

    upsert_pending_permission(
        &mut tx,
        PermissionGateType::OrderQuote,
        "order",
        &id,
        &perm_title,
        &perm_summary,
        quote_payload.clone(),
        "agent:guideline-quote",
    )
    .await?;

    record_order_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        "agent1_extracted",
        json!({ "total_price_idr": agent1.quote.total_price_idr, "used_llm": agent1.used_llm }),
    )
    .await?;

    tx.commit().await?;

    crate::telegram::spawn_notify_permission(
        state.clone(),
        PermissionGateType::OrderQuote,
        "order".to_string(),
        id.clone(),
        perm_title,
        perm_summary,
        quote_payload,
        "agent:guideline-quote".to_string(),
    );

    Ok(Json(fetch_order_detail(&state, &id).await?))
}

// ---------- Agent 2 Tahap 1: Outline Generator ----------

#[utoipa::path(
    post,
    path = "/api/v1/orders/{id}/agents/generate-outline",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Order ID")),
    responses(
        (status = 200, description = "Outline generated and held at outline_approval gate", body = OrderDetailDto)
    )
)]
pub async fn run_generate_outline(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<OrderDetailDto>, AppError> {
    principal.require_scope(ApiScope::OrdersWrite)?;
    let row = fetch_order_row(&state, &id).await?;
    let current_status = OrderStatus::from_db(&row.status);
    if !matches!(
        current_status,
        OrderStatus::Quoted | OrderStatus::OutlineApproval
    ) {
        return Err(AppError::Conflict(format!(
            "Agent 2 (Generate Outline) hanya bisa dijalankan pada status 'quoted' atau 'outline_approval' (saat ini '{}')",
            current_status.as_str()
        )));
    }
    let files: Vec<OrderFileRow> = sqlx::query_as(
        "SELECT id, order_id, file_kind, storage_key, filename, mime_type, size_bytes, created_at \
         FROM order_files WHERE order_id = ?",
    )
    .bind(&id)
    .fetch_all(&state.pool)
    .await?;

    let photo_filenames: Vec<String> = files
        .iter()
        .filter(|f| f.file_kind == "photo")
        .map(|f| f.filename.clone())
        .collect();
    let has_raw_docx = files.iter().any(|f| f.file_kind == "raw_docx");
    let has_guideline_file = files.iter().any(|f| f.file_kind == "guideline");

    let guideline: ExtractedGuideline = row
        .extracted_guideline_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .ok_or_else(|| {
            AppError::Conflict("Jalankan Agent 1 (Extract & Quote) terlebih dahulu.".to_string())
        })?;

    let outline = run_agent2_outline(
        &state.config,
        &OrderAgentInput {
            order_code: &row.order_code,
            client_name: &row.client_name,
            client_wa: &row.client_wa,
            major: &row.major,
            institution_name: &row.institution_name,
            report_type: ReportType::from_db(&row.report_type),
            package_type: PackageType::from_db(&row.package_type),
            deadline_at: &row.deadline_at,
            raw_notes: &row.raw_notes,
            guideline_text: &row.guideline_text,
            raw_docx_extracted_text: &row.raw_docx_extracted_text,
            photo_filenames: &photo_filenames,
            has_raw_docx,
            has_guideline_file,
        },
        &guideline,
    )
    .await;

    let outline_json = serde_json::to_string(&outline).unwrap_or_else(|_| "[]".to_string());
    let outline_missing = collect_outline_confirmation_items(&outline);
    let existing_quote: Option<QuoteEstimate> = row
        .quote_estimate_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());
    let ctx = WaDraftContext {
        order_code: &row.order_code,
        client_name: &row.client_name,
        report_type: ReportType::from_db(&row.report_type),
        package_type: PackageType::from_db(&row.package_type),
    };
    let synced_wa = reconcile_wa_reply_draft(
        row.wa_reply_draft.as_deref(),
        &ctx,
        Some(&guideline),
        existing_quote.as_ref(),
        &outline_missing,
    );
    let missing_items_wa = compose_confirmation_checklist_wa(
        &row.client_name,
        &row.order_code,
        &outline_missing,
        "Outline BAB",
    );
    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE orders SET outline_json = ?, wa_reply_draft = ?, status = 'outline_approval', updated_at = ? WHERE id = ?",
    )
    .bind(&outline_json)
    .bind(&synced_wa)
    .bind(&now)
    .bind(&id)
    .execute(&mut *tx)
    .await?;

    let perm_title = format!("Approval Outline: {} ({})", row.order_code, row.client_name);
    let perm_summary = format!(
        "{} bagian/BAB ({} Romawi, {} poin konfirmasi) menunggu approval sebelum build .docx.",
        outline.len(),
        outline
            .iter()
            .filter(|c| c.numbering_type == "roman")
            .count(),
        outline_missing.len()
    );
    let perm_payload = json!({
        "order_code": row.order_code,
        "client_name": row.client_name,
        "deadline_at": row.deadline_at,
        "report_type": row.report_type,
        "package_type": row.package_type,
        "generated_docx_filename": row.generated_docx_filename,
        "needs_confirmation_count": outline_missing.len(),
        "missing_items_wa": missing_items_wa,
        "chapters": outline,
        "outline": outline
    });

    upsert_pending_permission(
        &mut tx,
        PermissionGateType::OrderOutline,
        "order",
        &id,
        &perm_title,
        &perm_summary,
        perm_payload.clone(),
        "agent:outline-builder",
    )
    .await?;

    record_order_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        "outline_generated",
        json!({ "chapter_count": outline.len(), "status": "outline_approval" }),
    )
    .await?;

    tx.commit().await?;

    crate::telegram::spawn_notify_permission(
        state.clone(),
        PermissionGateType::OrderOutline,
        "order".to_string(),
        id.clone(),
        perm_title,
        perm_summary,
        perm_payload,
        "agent:outline-builder".to_string(),
    );

    Ok(Json(fetch_order_detail(&state, &id).await?))
}

// ---------- Agent 2 Tahap 2: Grounded Draft + Programmatic .docx Builder ----------

#[utoipa::path(
    post,
    path = "/api/v1/orders/{id}/agents/build-docx",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Order ID")),
    responses(
        (status = 200, description = "Formatted .docx built and stored", body = OrderDetailDto),
        (status = 409, description = "Outline must be approved before building .docx")
    )
)]
pub async fn run_build_docx(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<OrderDetailDto>, AppError> {
    principal.require_scope(ApiScope::OrdersWrite)?;
    let row = fetch_order_row(&state, &id).await?;
    let status = OrderStatus::from_db(&row.status);

    // Enforce Human-in-the-Loop gate: outline MUST be approved first!
    if matches!(
        status,
        OrderStatus::IntakePending | OrderStatus::Quoted | OrderStatus::OutlineApproval
    ) {
        return Err(AppError::Conflict(
            "Outline belum di-approve Eksekutif. Setujui gerbang 'outline_approval' di Inbox Permission sebelum generate .docx."
                .to_string(),
        ));
    }

    let guideline: ExtractedGuideline = row
        .extracted_guideline_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .ok_or_else(|| AppError::Conflict("Guideline belum diekstrak".to_string()))?;

    let outline: Vec<OutlineChapter> = row
        .outline_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .ok_or_else(|| AppError::Conflict("Outline belum dibuat".to_string()))?;

    let files: Vec<OrderFileRow> = sqlx::query_as(
        "SELECT id, order_id, file_kind, storage_key, filename, mime_type, size_bytes, created_at \
         FROM order_files WHERE order_id = ?",
    )
    .bind(&id)
    .fetch_all(&state.pool)
    .await?;
    let photo_filenames: Vec<String> = files
        .iter()
        .filter(|f| f.file_kind == "photo")
        .map(|f| f.filename.clone())
        .collect();

    let report_type = ReportType::from_db(&row.report_type);
    let draft_sections = run_agent2_draft_sections(
        &state.config,
        &OrderAgentInput {
            order_code: &row.order_code,
            client_name: &row.client_name,
            client_wa: &row.client_wa,
            major: &row.major,
            institution_name: &row.institution_name,
            report_type,
            package_type: PackageType::from_db(&row.package_type),
            deadline_at: &row.deadline_at,
            raw_notes: &row.raw_notes,
            guideline_text: &row.guideline_text,
            raw_docx_extracted_text: &row.raw_docx_extracted_text,
            photo_filenames: &photo_filenames,
            has_raw_docx: files.iter().any(|f| f.file_kind == "raw_docx"),
            has_guideline_file: files.iter().any(|f| f.file_kind == "guideline"),
        },
        &guideline,
        &outline,
    )
    .await;

    let title = format!("Laporan {} - {}", report_type.label(), row.order_code);
    let docx_bytes = build_formatted_docx(
        &title,
        report_type,
        &row.client_name,
        &row.major,
        &row.institution_name,
        &guideline,
        &draft_sections,
    )?;

    let filename = format!(
        "Laporan_{}_{}.docx",
        report_type.label(),
        row.order_code.replace('-', "_")
    );
    let storage_key = format!("orders/{id}/output/{}-{filename}", Uuid::now_v7());
    let docx_mime = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

    state
        .storage
        .put_object(&storage_key, docx_bytes.clone(), docx_mime)
        .await?;

    let draft_json = serde_json::to_string(&draft_sections).unwrap_or_else(|_| "[]".to_string());
    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let mut tx = state.pool.begin().await?;
    if row.generated_docx_key.is_some() {
        archive_order_revision(
            &mut tx,
            &row,
            "docx_replaced",
            Some("Arsip otomatis sebelum build .docx baru"),
            &actor_label,
            true,
        )
        .await?;
    }
    sqlx::query(
        "UPDATE orders SET draft_sections_json = ?, generated_docx_key = ?, \
         generated_docx_filename = ?, generated_docx_size_bytes = ?, qa_report_json = NULL, \
         updated_at = ? WHERE id = ?",
    )
    .bind(&draft_json)
    .bind(&storage_key)
    .bind(&filename)
    .bind(docx_bytes.len() as i64)
    .bind(&now)
    .bind(&id)
    .execute(&mut *tx)
    .await?;

    record_order_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        "docx_built",
        json!({
            "filename": filename,
            "size_bytes": docx_bytes.len(),
            "sections": draft_sections.len()
        }),
    )
    .await?;

    tx.commit().await?;

    if let Some(ref old_key) = row.generated_docx_key {
        if old_key != &storage_key
            && !is_docx_key_referenced_in_revisions(&state.pool, &id, old_key).await?
        {
            let _ = state.storage.delete_object(old_key).await;
        }
    }

    Ok(Json(fetch_order_detail(&state, &id).await?))
}

#[utoipa::path(
    get,
    path = "/api/v1/orders/{id}/docx",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Order ID")),
    responses(
        (status = 200, description = "Download generated .docx file"),
        (status = 404, description = "DOCX not generated yet")
    )
)]
pub async fn download_order_docx(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    principal.require_scope(ApiScope::OrdersRead)?;
    let row = fetch_order_row(&state, &id).await?;
    let key = row
        .generated_docx_key
        .ok_or_else(|| AppError::NotFound("File .docx belum dibuat untuk order ini".to_string()))?;
    let filename = row
        .generated_docx_filename
        .unwrap_or_else(|| format!("Laporan_{}.docx", row.order_code));
    let bytes = state.storage.get_object(&key).await?;

    let disp = format!(
        "attachment; filename=\"{}\"",
        sanitize_ascii_disposition_filename(&filename)
    );
    Ok((
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                    .to_string(),
            ),
            (header::CONTENT_DISPOSITION, disp),
        ],
        bytes,
    )
        .into_response())
}

// ---------- Agent 3: QA Reviewer ----------

#[utoipa::path(
    post,
    path = "/api/v1/orders/{id}/agents/run-qa",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Order ID")),
    responses(
        (status = 200, description = "QA completed and queued in Inbox Permission", body = OrderDetailDto),
        (status = 409, description = "Build .docx before running QA")
    )
)]
pub async fn run_order_qa(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<OrderDetailDto>, AppError> {
    principal.require_scope(ApiScope::OrdersWrite)?;
    let row = fetch_order_row(&state, &id).await?;
    let current_status = OrderStatus::from_db(&row.status);
    if !matches!(
        current_status,
        OrderStatus::Drafting | OrderStatus::QaReview | OrderStatus::ReadyToSend
    ) {
        return Err(AppError::Conflict(format!(
            "Agent 3 (QA Review) hanya bisa dijalankan pada status 'drafting', 'qa_review', atau 'ready_to_send' (saat ini '{}')",
            current_status.as_str()
        )));
    }

    let guideline: ExtractedGuideline = row
        .extracted_guideline_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .ok_or_else(|| AppError::Conflict("Guideline belum diekstrak".to_string()))?;

    let draft_sections: Vec<DraftChapter> = row
        .draft_sections_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .ok_or_else(|| {
            AppError::Conflict(
                "Draft & file .docx belum dibuat. Jalankan Build .docx dulu.".to_string(),
            )
        })?;

    let qa = run_agent3_qa_review(&state.config, &guideline, &draft_sections).await;
    let qa_json = serde_json::to_string(&qa).unwrap_or_else(|_| "{}".to_string());
    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE orders SET qa_report_json = ?, status = 'qa_review', updated_at = ? WHERE id = ?",
    )
    .bind(&qa_json)
    .bind(&now)
    .bind(&id)
    .execute(&mut *tx)
    .await?;

    let mut snapshot_row = row.clone();
    snapshot_row.qa_report_json = Some(qa_json.clone());
    snapshot_row.status = "qa_review".to_string();
    archive_order_revision(
        &mut tx,
        &snapshot_row,
        "qa_completed",
        Some(&qa.summary),
        &actor_label,
        false,
    )
    .await?;

    let qa_missing = collect_qa_confirmation_items(&qa);
    let missing_items_wa = compose_confirmation_checklist_wa(
        &row.client_name,
        &row.order_code,
        &qa_missing,
        "Audit QA Dokumen",
    );

    let perm_title = format!("QA Review: {} — Skor {}/100", row.order_code, qa.score);
    let perm_payload = json!({
        "order_code": row.order_code,
        "client_name": row.client_name,
        "deadline_at": row.deadline_at,
        "report_type": row.report_type,
        "package_type": row.package_type,
        "generated_docx_filename": row.generated_docx_filename,
        "score": qa.score,
        "passed": qa.passed,
        "typos_count": qa.typos.len(),
        "consistency_issues": qa.term_consistency.len(),
        "confirmation_markers": qa.confirmation_markers.len(),
        "missing_items_wa": missing_items_wa,
        "checklist": qa.checklist
    });

    upsert_pending_permission(
        &mut tx,
        PermissionGateType::OrderQa,
        "order",
        &id,
        &perm_title,
        &qa.summary,
        perm_payload.clone(),
        "agent:qa-reviewer",
    )
    .await?;

    record_order_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        "qa_reviewed",
        json!({ "score": qa.score, "passed": qa.passed }),
    )
    .await?;

    tx.commit().await?;

    crate::telegram::spawn_notify_permission(
        state.clone(),
        PermissionGateType::OrderQa,
        "order".to_string(),
        id.clone(),
        perm_title,
        qa.summary.clone(),
        perm_payload,
        "agent:qa-reviewer".to_string(),
    );

    Ok(Json(fetch_order_detail(&state, &id).await?))
}

// ---------- Content Flywheel Bridge: completed_acc -> Anonymized Research Idea ----------

#[utoipa::path(
    post,
    path = "/api/v1/orders/{id}/flywheel",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Order ID")),
    responses(
        (status = 201, description = "Anonymized case study sent to Research & Ide", body = ResearchIdeaDto),
        (status = 409, description = "Order must be completed_acc")
    )
)]
pub async fn trigger_order_flywheel(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<ResearchIdeaDto>), AppError> {
    principal.require_scope(ApiScope::OrdersWrite)?;
    principal.require_scope(ApiScope::ResearchWrite)?;

    let row = fetch_order_row(&state, &id).await?;
    if OrderStatus::from_db(&row.status) != OrderStatus::CompletedAcc {
        return Err(AppError::Conflict(
            "Tombol Flywheel hanya tersedia untuk order berstatus 'completed_acc' (Selesai ACC)."
                .to_string(),
        ));
    }

    if let Some(ref existing_idea_id) = row.flywheel_idea_id {
        if let Ok(existing) = fetch_research_idea(&state, existing_idea_id).await {
            return Ok((StatusCode::OK, Json(existing)));
        }
    }

    let guideline: Option<ExtractedGuideline> = row
        .extracted_guideline_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());
    let qa_report: Option<QaReport> = row
        .qa_report_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());

    let res = run_flywheel_anonymizer(
        &state.config,
        &row.order_code,
        &row.client_name,
        &row.client_wa,
        &row.institution_name,
        ReportType::from_db(&row.report_type),
        &format!("{}\n{}", row.raw_notes, row.raw_docx_extracted_text),
        guideline.as_ref(),
        qa_report.as_ref(),
    )
    .await;

    let idea_id = Uuid::now_v7().to_string();
    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();
    let outline_json =
        serde_json::to_string(&res.outline_points).unwrap_or_else(|_| "[]".to_string());
    let tags_json = serde_json::to_string(&res.tags).unwrap_or_else(|_| "[]".to_string());
    let anon_json =
        serde_json::to_string(&res.anonymization_report).unwrap_or_else(|_| "{}".to_string());

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO research_ideas \
         (id, source_type, source_order_id, idea_type, title, hook, angle, outline_points, \
          target_category, tags, status, anonymization_report, created_by, created_at, updated_at) \
         VALUES (?, 'order_flywheel', ?, ?, ?, ?, ?, ?, ?, ?, 'pending', ?, ?, ?, ?)",
    )
    .bind(&idea_id)
    .bind(&id)
    .bind(res.idea_type.as_str())
    .bind(&res.title)
    .bind(&res.hook)
    .bind(&res.angle)
    .bind(&outline_json)
    .bind(&res.target_category)
    .bind(&tags_json)
    .bind(&anon_json)
    .bind("agent:flywheel-anonymizer")
    .bind(&now)
    .bind(&now)
    .execute(&mut *tx)
    .await?;

    sqlx::query("UPDATE orders SET flywheel_idea_id = ?, updated_at = ? WHERE id = ?")
        .bind(&idea_id)
        .bind(&now)
        .bind(&id)
        .execute(&mut *tx)
        .await?;

    let perm_title = format!("Studi Kasus Anonim: {}", res.title);
    let perm_summary = format!(
        "Ide {} dari order selesai (100% PII dibersihkan: {}).",
        res.idea_type.as_str(),
        res.anonymization_report.scrubbed_categories.join(", ")
    );
    let perm_payload = json!({
        "idea_type": res.idea_type.as_str(),
        "source_type": "order_flywheel",
        "hook": res.hook,
        "angle": res.angle,
        "outline_points": res.outline_points,
        "anonymization_report": res.anonymization_report
    });

    upsert_pending_permission(
        &mut tx,
        PermissionGateType::ResearchIdea,
        "research_idea",
        &idea_id,
        &perm_title,
        &perm_summary,
        perm_payload.clone(),
        "agent:flywheel-anonymizer",
    )
    .await?;

    record_order_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        "flywheel_sent",
        json!({
            "research_idea_id": idea_id,
            "idea_type": res.idea_type.as_str(),
            "pii_verified_clean": res.anonymization_report.pii_verified_clean
        }),
    )
    .await?;

    tx.commit().await?;

    crate::telegram::spawn_notify_permission(
        state.clone(),
        PermissionGateType::ResearchIdea,
        "research_idea".to_string(),
        idea_id.clone(),
        perm_title,
        perm_summary,
        perm_payload,
        "agent:flywheel-anonymizer".to_string(),
    );

    Ok((
        StatusCode::CREATED,
        Json(fetch_research_idea(&state, &idea_id).await?),
    ))
}

// ============================================================
// Phase 2 — External Worker Endpoints (`diformat/worker-agents`)
// ============================================================

const DOCX_MIME: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

#[utoipa::path(
    post,
    path = "/api/v1/orders/{id}/docx",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Order ID")),
    responses(
        (status = 200, description = "Worker-built .docx uploaded and attached", body = UploadOrderDocxResponse),
        (status = 400, description = "Invalid or missing .docx file"),
        (status = 404, description = "Order not found")
    )
)]
pub async fn upload_order_docx(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<Json<UploadOrderDocxResponse>, AppError> {
    principal.require_scope(ApiScope::OrdersWrite)?;
    let row = fetch_order_row(&state, &id).await?;
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let mut uploaded: Option<(String, Vec<u8>)> = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Failed reading multipart field: {e}")))?
    {
        let name = field.name().unwrap_or("").to_string();
        if name != "docx" && name != "file" {
            continue;
        }
        let fallback = format!("Laporan_{}.docx", row.order_code);
        let filename = sanitize_filename(field.file_name(), &fallback);
        let bytes = field
            .bytes()
            .await
            .map_err(|e| AppError::BadRequest(format!("Failed reading docx bytes: {e}")))?
            .to_vec();
        uploaded = Some((filename, bytes));
        if name == "docx" {
            break;
        }
    }

    let (raw_filename, bytes) = uploaded
        .ok_or_else(|| AppError::BadRequest("Missing multipart file field 'docx'".to_string()))?;

    if bytes.is_empty() {
        return Err(AppError::BadRequest(
            "Uploaded .docx file is empty".to_string(),
        ));
    }
    if bytes.len() > MAX_ORDER_FILE_BYTES {
        return Err(AppError::PayloadTooLarge(
            "Uploaded .docx file exceeds 15 MB limit".to_string(),
        ));
    }
    if !raw_filename.to_lowercase().ends_with(".docx") {
        return Err(AppError::BadRequest(
            "Uploaded file must have a .docx extension".to_string(),
        ));
    }
    // OOXML .docx is a ZIP archive starting with PK\x03\x04
    if bytes.len() < 4 || &bytes[0..4] != b"PK\x03\x04" {
        return Err(AppError::BadRequest(
            "Uploaded file is not a valid OOXML .docx archive".to_string(),
        ));
    }

    let storage_key = format!("orders/{id}/generated/worker-{}.docx", Uuid::now_v7());
    let size_bytes = bytes.len() as i64;
    state
        .storage
        .put_object(&storage_key, bytes, DOCX_MIME)
        .await?;

    let now = Utc::now().to_rfc3339();
    let mut tx = state.pool.begin().await?;
    if row.generated_docx_key.is_some() {
        archive_order_revision(
            &mut tx,
            &row,
            "docx_replaced",
            Some("Arsip otomatis sebelum upload .docx worker baru"),
            &actor_label,
            true,
        )
        .await?;
    }
    sqlx::query(
        "UPDATE orders SET generated_docx_key = ?, generated_docx_filename = ?, \
         generated_docx_size_bytes = ?, qa_report_json = NULL, updated_at = ? WHERE id = ?",
    )
    .bind(&storage_key)
    .bind(&raw_filename)
    .bind(size_bytes)
    .bind(&now)
    .bind(&id)
    .execute(&mut *tx)
    .await?;

    record_order_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        "worker_docx_uploaded",
        json!({
            "filename": raw_filename,
            "size_bytes": size_bytes,
            "storage_key": storage_key
        }),
    )
    .await?;
    tx.commit().await?;

    if let Some(old_key) = row.generated_docx_key {
        if old_key != storage_key
            && !is_docx_key_referenced_in_revisions(&state.pool, &id, &old_key).await?
        {
            let _ = state.storage.delete_object(&old_key).await;
        }
    }

    Ok(Json(UploadOrderDocxResponse {
        order_id: id,
        filename: raw_filename,
        size_bytes,
        storage_key,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/orders/{id}/qa-previews",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Order ID")),
    responses(
        (status = 200, description = "QA page preview images uploaded (replacing previous previews)", body = UploadQaPreviewsResponse),
        (status = 400, description = "Invalid or missing preview images"),
        (status = 404, description = "Order not found")
    )
)]
pub async fn upload_order_qa_previews(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<Json<UploadQaPreviewsResponse>, AppError> {
    principal.require_scope(ApiScope::OrdersWrite)?;
    let _row = fetch_order_row(&state, &id).await?;
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    struct NewPreview {
        id: String,
        storage_key: String,
        filename: String,
        mime_type: String,
        size_bytes: i64,
        url: String,
    }

    let mut items: Vec<(String, Vec<u8>)> = Vec::new();
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Failed reading multipart field: {e}")))?
    {
        let name = field.name().unwrap_or("").to_string();
        if name != "previews" && name != "preview" {
            continue;
        }
        let fallback = format!("page-{:02}.png", items.len() + 1);
        let filename = sanitize_filename(field.file_name(), &fallback);
        let bytes = field
            .bytes()
            .await
            .map_err(|e| AppError::BadRequest(format!("Failed reading preview bytes: {e}")))?
            .to_vec();
        if bytes.is_empty() {
            continue;
        }
        items.push((filename, bytes));
    }

    if items.is_empty() {
        return Err(AppError::BadRequest(
            "No preview images provided in multipart field 'previews'".to_string(),
        ));
    }

    let mut new_rows: Vec<NewPreview> = Vec::with_capacity(items.len());
    for (filename, bytes) in items {
        let validated = validate_image_bytes(&bytes, state.config.max_slide_bytes)?;
        let fid = Uuid::now_v7().to_string();
        let storage_key = format!("orders/{id}/qa-previews/{fid}-{filename}");
        state
            .storage
            .put_object(&storage_key, bytes, validated.mime_type)
            .await?;
        let url = state.storage.public_url(&storage_key);
        new_rows.push(NewPreview {
            id: fid,
            storage_key,
            filename,
            mime_type: validated.mime_type.to_string(),
            size_bytes: validated.size_bytes,
            url,
        });
    }

    let old_keys: Vec<(String,)> = sqlx::query_as(
        "SELECT storage_key FROM order_files WHERE order_id = ? AND file_kind = 'qa_preview'",
    )
    .bind(&id)
    .fetch_all(&state.pool)
    .await?;

    let now = Utc::now().to_rfc3339();
    let preview_urls: Vec<String> = new_rows.iter().map(|r| r.url.clone()).collect();
    let count = new_rows.len();

    let mut tx = state.pool.begin().await?;
    sqlx::query("DELETE FROM order_files WHERE order_id = ? AND file_kind = 'qa_preview'")
        .bind(&id)
        .execute(&mut *tx)
        .await?;

    for item in new_rows {
        sqlx::query(
            "INSERT INTO order_files (id, order_id, file_kind, storage_key, filename, mime_type, size_bytes, created_at) \
             VALUES (?, ?, 'qa_preview', ?, ?, ?, ?, ?)",
        )
        .bind(&item.id)
        .bind(&id)
        .bind(&item.storage_key)
        .bind(&item.filename)
        .bind(&item.mime_type)
        .bind(item.size_bytes)
        .bind(&now)
        .execute(&mut *tx)
        .await?;
    }

    record_order_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        "worker_qa_previews_uploaded",
        json!({ "count": count }),
    )
    .await?;
    tx.commit().await?;

    let referenced_previews = referenced_preview_keys_in_revisions(&state.pool, &id).await?;
    for (old_key,) in old_keys {
        if !referenced_previews.contains(&old_key) {
            let _ = state.storage.delete_object(&old_key).await;
        }
    }

    Ok(Json(UploadQaPreviewsResponse {
        order_id: id,
        count,
        preview_urls,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/orders/{id}/worker/{stage}",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    params(
        ("id" = String, Path, description = "Order ID"),
        ("stage" = String, Path, description = "Worker stage: quote | outline | qa")
    ),
    request_body = WorkerStageSubmitRequest,
    responses(
        (status = 200, description = "Stage artifacts saved and /inbox gate opened", body = OrderDetailDto),
        (status = 400, description = "Invalid stage or missing required fields"),
        (status = 409, description = "Order status precondition not met or .docx missing")
    )
)]
pub async fn submit_worker_stage(
    State(state): State<AppState>,
    principal: Principal,
    Path((id, stage)): Path<(String, String)>,
    Json(payload): Json<WorkerStageSubmitRequest>,
) -> Result<Json<OrderDetailDto>, AppError> {
    principal.require_scope(ApiScope::OrdersWrite)?;
    let row = fetch_order_row(&state, &id).await?;
    let current_status = OrderStatus::from_db(&row.status);
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();
    let stage_norm = stage.trim().to_lowercase();
    let now = Utc::now().to_rfc3339();

    let default_agent_id = match stage_norm.as_str() {
        "quote" => "agent:worker-quote",
        "outline" => "agent:worker-outline",
        "qa" => "agent:worker-qa",
        other => {
            return Err(AppError::BadRequest(format!(
                "Invalid worker stage '{other}': expected 'quote', 'outline', or 'qa'"
            )));
        }
    };

    // Keep created_by prefixed with `agent:` so Dashboard formatReporterName()
    // renders humanized team names (Workers · Estimator / Penyusun / QA Reviewer).
    let created_by = payload
        .agent_identity
        .as_deref()
        .map(str::trim)
        .filter(|s| s.starts_with("agent:") && s.len() > "agent:".len())
        .unwrap_or(default_agent_id)
        .to_string();

    let mut tx = state.pool.begin().await?;

    let pending_tg_alert: (PermissionGateType, String, String, serde_json::Value) = match stage_norm
        .as_str()
    {
        "quote" => {
            if !matches!(
                current_status,
                OrderStatus::IntakePending | OrderStatus::Quoted
            ) {
                return Err(AppError::Conflict(format!(
                    "Stage 'quote' tidak dapat dikirim saat status order '{}'",
                    current_status.as_str()
                )));
            }
            let guideline = payload.extracted_guideline.ok_or_else(|| {
                AppError::BadRequest("Field 'extracted_guideline' wajib diisi".to_string())
            })?;
            let quote = payload.quote_estimate.ok_or_else(|| {
                AppError::BadRequest("Field 'quote_estimate' wajib diisi".to_string())
            })?;
            let ctx = WaDraftContext {
                order_code: &row.order_code,
                client_name: &row.client_name,
                report_type: ReportType::from_db(&row.report_type),
                package_type: PackageType::from_db(&row.package_type),
            };
            let wa_draft = reconcile_wa_reply_draft(
                payload.wa_reply_draft.as_deref(),
                &ctx,
                Some(&guideline),
                Some(&quote),
                &[],
            );

            let guideline_json =
                serde_json::to_string(&guideline).unwrap_or_else(|_| "{}".to_string());
            let quote_json = serde_json::to_string(&quote).unwrap_or_else(|_| "{}".to_string());

            sqlx::query(
                "UPDATE orders SET extracted_guideline_json = ?, quote_estimate_json = ?, \
                 wa_reply_draft = ?, updated_at = ? WHERE id = ?",
            )
            .bind(&guideline_json)
            .bind(&quote_json)
            .bind(&wa_draft)
            .bind(&now)
            .bind(&id)
            .execute(&mut *tx)
            .await?;

            let title = payload
                .title
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    format!(
                        "[{}] Estimasi & Panduan Siap (Rp {})",
                        row.order_code, quote.total_price_idr
                    )
                });
            let summary = payload
                .summary
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    format!(
                        "Estimasi ~{} hal ({}), bahan kurang: {} item. Cek & ACC untuk lanjut outline.",
                        quote.estimated_pages,
                        quote.urgency_level,
                        guideline.missing_materials.len()
                    )
                });

            let mut perm_payload =
                permission_payload_for_quote(&row.order_code, &guideline, &quote, &wa_draft);
            if let Some(obj) = perm_payload.as_object_mut() {
                obj.insert("client_name".to_string(), json!(row.client_name));
                obj.insert("deadline_at".to_string(), json!(row.deadline_at));
                obj.insert("report_type".to_string(), json!(row.report_type));
                obj.insert("package_type".to_string(), json!(row.package_type));
                obj.insert(
                    "generated_docx_filename".to_string(),
                    json!(row.generated_docx_filename),
                );
                obj.insert("submitted_by".to_string(), json!(actor_label));
            }

            upsert_pending_permission(
                &mut tx,
                PermissionGateType::OrderQuote,
                "order",
                &id,
                &title,
                &summary,
                perm_payload.clone(),
                &created_by,
            )
            .await?;

            record_order_activity(
                &mut *tx,
                &id,
                actor_type,
                &actor_id,
                &actor_label,
                "worker_stage_submitted",
                json!({
                    "stage": "quote",
                    "agent_identity": created_by,
                    "total_price_idr": quote.total_price_idr
                }),
            )
            .await?;

            (PermissionGateType::OrderQuote, title, summary, perm_payload)
        }
        "outline" => {
            if current_status != OrderStatus::Quoted {
                return Err(AppError::Conflict(format!(
                    "Stage 'outline' membutuhkan status 'quoted' (saat ini '{}')",
                    current_status.as_str()
                )));
            }
            let outline = payload.outline.filter(|o| !o.is_empty()).ok_or_else(|| {
                AppError::BadRequest("Field 'outline' wajib non-kosong".to_string())
            })?;

            let outline_missing = collect_outline_confirmation_items(&outline);
            let existing_guideline: Option<ExtractedGuideline> = row
                .extracted_guideline_json
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok());
            let existing_quote: Option<QuoteEstimate> = row
                .quote_estimate_json
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok());
            let ctx = WaDraftContext {
                order_code: &row.order_code,
                client_name: &row.client_name,
                report_type: ReportType::from_db(&row.report_type),
                package_type: PackageType::from_db(&row.package_type),
            };
            let synced_wa = reconcile_wa_reply_draft(
                payload
                    .wa_reply_draft
                    .as_deref()
                    .or(row.wa_reply_draft.as_deref()),
                &ctx,
                existing_guideline.as_ref(),
                existing_quote.as_ref(),
                &outline_missing,
            );
            let missing_items_wa = payload
                .missing_items_wa
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    compose_confirmation_checklist_wa(
                        &row.client_name,
                        &row.order_code,
                        &outline_missing,
                        "Outline BAB",
                    )
                });

            let outline_json = serde_json::to_string(&outline).unwrap_or_else(|_| "[]".to_string());
            sqlx::query(
                "UPDATE orders SET outline_json = ?, wa_reply_draft = ?, status = 'outline_approval', updated_at = ? WHERE id = ?",
            )
            .bind(&outline_json)
            .bind(&synced_wa)
            .bind(&now)
            .bind(&id)
            .execute(&mut *tx)
            .await?;

            let title = payload
                .title
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    format!("[{}] Izin Outline ({} BAB)", row.order_code, outline.len())
                });
            let summary = payload
                .summary
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    format!(
                        "{} bagian/BAB siap ditinjau ({} poin konfirmasi). ACC untuk membuka tahap penyusunan & rakit .docx.",
                        outline.len(),
                        outline_missing.len()
                    )
                });

            let perm_payload = json!({
                "order_code": row.order_code,
                "client_name": row.client_name,
                "deadline_at": row.deadline_at,
                "report_type": row.report_type,
                "package_type": row.package_type,
                "generated_docx_filename": row.generated_docx_filename,
                "chapter_count": outline.len(),
                "needs_confirmation_count": outline_missing.len(),
                "missing_items_wa": missing_items_wa,
                "outline": outline,
                "submitted_by": actor_label
            });

            upsert_pending_permission(
                &mut tx,
                PermissionGateType::OrderOutline,
                "order",
                &id,
                &title,
                &summary,
                perm_payload.clone(),
                &created_by,
            )
            .await?;

            record_order_activity(
                &mut *tx,
                &id,
                actor_type,
                &actor_id,
                &actor_label,
                "worker_stage_submitted",
                json!({
                    "stage": "outline",
                    "agent_identity": created_by,
                    "chapter_count": outline.len()
                }),
            )
            .await?;

            (
                PermissionGateType::OrderOutline,
                title,
                summary,
                perm_payload,
            )
        }
        "qa" => {
            if current_status != OrderStatus::Drafting {
                return Err(AppError::Conflict(format!(
                    "Stage 'qa' membutuhkan status 'drafting' (saat ini '{}')",
                    current_status.as_str()
                )));
            }
            if row.generated_docx_key.is_none() {
                return Err(AppError::Conflict(
                    "Upload file .docx via POST /api/v1/orders/{id}/docx terlebih dahulu sebelum submit QA."
                        .to_string(),
                ));
            }
            let qa_report = payload
                .qa_report
                .ok_or_else(|| AppError::BadRequest("Field 'qa_report' wajib diisi".to_string()))?;

            let preview_urls = if !payload.preview_urls.is_empty() {
                let mut validated = Vec::with_capacity(payload.preview_urls.len());
                for raw_url in &payload.preview_urls {
                    let trimmed = raw_url.trim();
                    let parsed = url::Url::parse(trimmed).map_err(|_| {
                        AppError::BadRequest(format!("URL preview QA tidak valid: '{trimmed}'"))
                    })?;
                    if !matches!(parsed.scheme(), "http" | "https") {
                        return Err(AppError::BadRequest(format!(
                            "URL preview QA harus memakai http:// atau https:// (ditemukan '{}')",
                            parsed.scheme()
                        )));
                    }
                    validated.push(trimmed.to_string());
                }
                validated
            } else {
                let keys: Vec<(String,)> = sqlx::query_as(
                    "SELECT storage_key FROM order_files \
                     WHERE order_id = ? AND file_kind = 'qa_preview' ORDER BY created_at ASC",
                )
                .bind(&id)
                .fetch_all(&mut *tx)
                .await?;
                keys.into_iter()
                    .map(|(k,)| state.storage.public_url(&k))
                    .collect()
            };

            let qa_json = serde_json::to_string(&qa_report).unwrap_or_else(|_| "{}".to_string());
            if let Some(ref draft_sections) = payload.draft_sections {
                let draft_json =
                    serde_json::to_string(draft_sections).unwrap_or_else(|_| "[]".to_string());
                sqlx::query(
                    "UPDATE orders SET draft_sections_json = ?, qa_report_json = ?, \
                     status = 'qa_review', updated_at = ? WHERE id = ?",
                )
                .bind(&draft_json)
                .bind(&qa_json)
                .bind(&now)
                .bind(&id)
                .execute(&mut *tx)
                .await?;
            } else {
                sqlx::query(
                    "UPDATE orders SET qa_report_json = ?, status = 'qa_review', updated_at = ? WHERE id = ?",
                )
                .bind(&qa_json)
                .bind(&now)
                .bind(&id)
                .execute(&mut *tx)
                .await?;
            }

            let build_version = payload
                .build_version
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("v1")
                .to_string();

            let mut snapshot_row = row.clone();
            if let Some(ref draft_sections) = payload.draft_sections {
                snapshot_row.draft_sections_json = Some(
                    serde_json::to_string(draft_sections).unwrap_or_else(|_| "[]".to_string()),
                );
            }
            snapshot_row.qa_report_json = Some(qa_json.clone());
            snapshot_row.status = "qa_review".to_string();
            archive_order_revision(
                &mut tx,
                &snapshot_row,
                "worker_qa_submitted",
                Some(&build_version),
                &created_by,
                false,
            )
            .await?;

            let title = payload
                .title
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    format!(
                        "[{}] Audit QA {}/100 ({})",
                        row.order_code, qa_report.score, build_version
                    )
                });
            let summary = payload
                .summary
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| qa_report.summary.clone());

            let missing_items_wa = payload
                .missing_items_wa
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    let qa_missing = collect_qa_confirmation_items(&qa_report);
                    compose_confirmation_checklist_wa(
                        &row.client_name,
                        &row.order_code,
                        &qa_missing,
                        "Audit QA Dokumen",
                    )
                });

            let perm_payload = json!({
                "order_code": row.order_code,
                "client_name": row.client_name,
                "deadline_at": row.deadline_at,
                "report_type": row.report_type,
                "package_type": row.package_type,
                "generated_docx_filename": row.generated_docx_filename,
                "score": qa_report.score,
                "passed": qa_report.passed,
                "build_version": build_version,
                "confirmation_markers_count": qa_report.confirmation_markers.len(),
                "missing_items_wa": missing_items_wa,
                "preview_urls": preview_urls,
                "qa_report": qa_report,
                "submitted_by": actor_label
            });

            upsert_pending_permission(
                &mut tx,
                PermissionGateType::OrderQa,
                "order",
                &id,
                &title,
                &summary,
                perm_payload.clone(),
                &created_by,
            )
            .await?;

            record_order_activity(
                &mut *tx,
                &id,
                actor_type,
                &actor_id,
                &actor_label,
                "worker_stage_submitted",
                json!({
                    "stage": "qa",
                    "agent_identity": created_by,
                    "build_version": build_version,
                    "score": qa_report.score,
                    "passed": qa_report.passed
                }),
            )
            .await?;

            (PermissionGateType::OrderQa, title, summary, perm_payload)
        }
        _ => unreachable!(),
    };

    tx.commit().await?;

    let (gate_type, alert_title, alert_summary, alert_payload) = pending_tg_alert;
    crate::telegram::spawn_notify_permission(
        state.clone(),
        gate_type,
        "order".to_string(),
        id.clone(),
        alert_title,
        alert_summary,
        alert_payload,
        created_by,
    );

    Ok(Json(fetch_order_detail(&state, &id).await?))
}

// ============================================================
// Executive Controls: Client File Edit/Delete, State Rollback & Revision Download
// ============================================================

#[utoipa::path(
    put,
    path = "/api/v1/orders/{id}/files/{file_id}",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    params(
        ("id" = String, Path, description = "Order ID"),
        ("file_id" = String, Path, description = "Order file ID")
    ),
    responses(
        (status = 200, description = "Client file replaced", body = OrderDetailDto),
        (status = 400, description = "Invalid file or cannot replace qa_preview"),
        (status = 403, description = "Admin only"),
        (status = 404, description = "Order or file not found")
    )
)]
pub async fn replace_order_file(
    State(state): State<AppState>,
    principal: Principal,
    Path((id, file_id)): Path<(String, String)>,
    mut multipart: Multipart,
) -> Result<Json<OrderDetailDto>, AppError> {
    principal.require_admin()?;
    let order = fetch_order_row(&state, &id).await?;
    let existing: OrderFileRow = sqlx::query_as(
        "SELECT id, order_id, file_kind, storage_key, filename, mime_type, size_bytes, created_at \
         FROM order_files WHERE id = ? AND order_id = ?",
    )
    .bind(&file_id)
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("File klien tidak ditemukan".to_string()))?;

    if existing.file_kind == "qa_preview" {
        return Err(AppError::BadRequest(
            "File qa_preview dikelola oleh pipeline QA dan tidak dapat diganti di panel file klien."
                .to_string(),
        ));
    }

    let mut requested_kind: Option<String> = None;
    let mut uploaded: Option<(String, Vec<u8>)> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Failed reading multipart field: {e}")))?
    {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "file_kind" => {
                let v = field.text().await.map_err(bad_mp)?;
                let trimmed = v.trim().to_lowercase();
                if !trimmed.is_empty() {
                    requested_kind = Some(trimmed);
                }
            }
            "file" | "raw_docx" | "raw_docs" | "guideline" | "guidelines" | "guideline_file"
            | "photo" | "photos" | "scanned_doc" | "scanned_docs" | "scan_doc" | "scan_docs"
            | "scans" => {
                let filename = sanitize_filename(field.file_name(), "upload.bin");
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|e| AppError::BadRequest(format!("Failed reading file bytes: {e}")))?
                    .to_vec();
                if !bytes.is_empty() {
                    uploaded = Some((filename, bytes));
                }
            }
            _ => {}
        }
    }

    let (new_filename, bytes) = uploaded
        .ok_or_else(|| AppError::BadRequest("File pengganti wajib diunggah.".to_string()))?;

    let target_kind = requested_kind.unwrap_or_else(|| existing.file_kind.clone());
    if !matches!(
        target_kind.as_str(),
        "raw_docx" | "guideline" | "photo" | "scanned_doc"
    ) {
        return Err(AppError::BadRequest(format!(
            "file_kind '{target_kind}' tidak valid (gunakan raw_docx, guideline, photo, atau scanned_doc)."
        )));
    }

    let (mime_type, ext) = validate_order_upload(&new_filename, &bytes, &target_kind)?;
    if target_kind != existing.file_kind {
        let existing_target_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM order_files WHERE order_id = ? AND file_kind = ?",
        )
        .bind(&id)
        .bind(&target_kind)
        .fetch_one(&state.pool)
        .await?;
        let limit = max_files_for_kind(&target_kind);
        if existing_target_count as usize >= limit {
            return Err(AppError::BadRequest(format!(
                "Maksimal {limit} file untuk kategori {} per order.",
                kind_display_label(&target_kind)
            )));
        }
    }
    let new_storage_key = format!("orders/{id}/{}.{ext}", Uuid::now_v7());
    state
        .storage
        .put_object(&new_storage_key, bytes.clone(), &mime_type)
        .await?;

    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE order_files SET file_kind = ?, storage_key = ?, filename = ?, mime_type = ?, \
         size_bytes = ?, created_at = ? WHERE id = ? AND order_id = ?",
    )
    .bind(&target_kind)
    .bind(&new_storage_key)
    .bind(&new_filename)
    .bind(&mime_type)
    .bind(bytes.len() as i64)
    .bind(&now)
    .bind(&file_id)
    .bind(&id)
    .execute(&mut *tx)
    .await?;

    if target_kind == "guideline" {
        let extracted = extract_text_from_upload(&bytes, &new_filename, &mime_type);
        if !extracted.trim().is_empty() {
            let next_guide = if order.guideline_text.trim().is_empty() {
                extracted.trim().to_string()
            } else {
                format!("{}\n\n{}", order.guideline_text.trim(), extracted.trim())
            };
            sqlx::query("UPDATE orders SET guideline_text = ?, updated_at = ? WHERE id = ?")
                .bind(&next_guide)
                .bind(&now)
                .bind(&id)
                .execute(&mut *tx)
                .await?;
        } else {
            sqlx::query("UPDATE orders SET updated_at = ? WHERE id = ?")
                .bind(&now)
                .bind(&id)
                .execute(&mut *tx)
                .await?;
        }
    } else {
        sqlx::query("UPDATE orders SET updated_at = ? WHERE id = ?")
            .bind(&now)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
    }

    record_order_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        "client_file_replaced",
        json!({
            "file_id": file_id,
            "old_filename": existing.filename,
            "new_filename": new_filename,
            "old_kind": existing.file_kind,
            "file_kind": target_kind
        }),
    )
    .await?;
    tx.commit().await?;

    if existing.storage_key != new_storage_key {
        let _ = state.storage.delete_object(&existing.storage_key).await;
    }

    if existing.file_kind == "raw_docx" || target_kind == "raw_docx" {
        recompute_raw_docx_extracted_text(&state, &id).await?;
    }

    Ok(Json(fetch_order_detail(&state, &id).await?))
}

#[utoipa::path(
    delete,
    path = "/api/v1/orders/{id}/files/{file_id}",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    params(
        ("id" = String, Path, description = "Order ID"),
        ("file_id" = String, Path, description = "Order file ID")
    ),
    responses(
        (status = 200, description = "Client file deleted", body = OrderDetailDto),
        (status = 400, description = "Cannot delete qa_preview"),
        (status = 403, description = "Admin only"),
        (status = 404, description = "Order or file not found")
    )
)]
pub async fn delete_order_file(
    State(state): State<AppState>,
    principal: Principal,
    Path((id, file_id)): Path<(String, String)>,
) -> Result<Json<OrderDetailDto>, AppError> {
    principal.require_admin()?;
    let _order = fetch_order_row(&state, &id).await?;
    let existing: OrderFileRow = sqlx::query_as(
        "SELECT id, order_id, file_kind, storage_key, filename, mime_type, size_bytes, created_at \
         FROM order_files WHERE id = ? AND order_id = ?",
    )
    .bind(&file_id)
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("File klien tidak ditemukan".to_string()))?;

    if existing.file_kind == "qa_preview" {
        return Err(AppError::BadRequest(
            "File qa_preview dikelola oleh pipeline QA dan tidak dapat dihapus dari panel file klien."
                .to_string(),
        ));
    }

    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let mut tx = state.pool.begin().await?;
    sqlx::query("DELETE FROM order_files WHERE id = ? AND order_id = ?")
        .bind(&file_id)
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE orders SET updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    record_order_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        "client_file_deleted",
        json!({
            "file_id": file_id,
            "filename": existing.filename,
            "file_kind": existing.file_kind
        }),
    )
    .await?;
    tx.commit().await?;

    let _ = state.storage.delete_object(&existing.storage_key).await;

    if existing.file_kind == "raw_docx" {
        recompute_raw_docx_extracted_text(&state, &id).await?;
    }

    Ok(Json(fetch_order_detail(&state, &id).await?))
}

#[utoipa::path(
    post,
    path = "/api/v1/orders/{id}/state",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Order ID")),
    request_body = TransitionOrderStateRequest,
    responses(
        (status = 200, description = "Order state updated / rolled back", body = OrderDetailDto),
        (status = 400, description = "Target status matches current status"),
        (status = 403, description = "Admin only"),
        (status = 404, description = "Order not found")
    )
)]
pub async fn transition_order_state(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    Json(payload): Json<TransitionOrderStateRequest>,
) -> Result<Json<OrderDetailDto>, AppError> {
    principal.require_admin()?;
    let existing = fetch_order_row(&state, &id).await?;
    let old_status = OrderStatus::from_db(&existing.status);
    let target_status = payload.target_status;

    if old_status == target_status {
        return Err(AppError::BadRequest(format!(
            "Order sudah berada di status '{}'",
            target_status.as_str()
        )));
    }

    let is_rollback = target_status.stage_index() < old_status.stage_index();
    let reason = payload
        .reason
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let should_archive = payload.archive_snapshot.unwrap_or(true);
    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let completed_at = if target_status == OrderStatus::CompletedAcc {
        existing.completed_at.clone().or_else(|| Some(now.clone()))
    } else {
        None
    };

    let mut tx = state.pool.begin().await?;
    let archived_rev = if should_archive
        && (existing.generated_docx_key.is_some() || existing.qa_report_json.is_some())
    {
        archive_order_revision(
            &mut tx,
            &existing,
            if is_rollback {
                "status_reverted"
            } else {
                "status_changed"
            },
            reason.as_deref(),
            &actor_label,
            true,
        )
        .await?
    } else {
        None
    };

    sqlx::query("UPDATE orders SET status = ?, updated_at = ?, completed_at = ? WHERE id = ?")
        .bind(target_status.as_str())
        .bind(&now)
        .bind(&completed_at)
        .bind(&id)
        .execute(&mut *tx)
        .await?;

    if is_rollback {
        let close_note = match reason {
            Some(ref r) => format!(
                "Ditutup otomatis karena order dikembalikan ke '{}': {r}",
                target_status.as_str()
            ),
            None => format!(
                "Ditutup otomatis karena order dikembalikan ke '{}'",
                target_status.as_str()
            ),
        };
        sqlx::query(
            "UPDATE permission_requests \
             SET status = 'rejected', decision_note = ?, decided_by = ?, decided_at = ? \
             WHERE entity_type = 'order' AND entity_id = ? AND status = 'pending'",
        )
        .bind(&close_note)
        .bind(&actor_label)
        .bind(&now)
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    } else {
        let approve_note = reason.as_deref().or(Some("Disetujui via ubah state order"));
        if matches!(
            target_status,
            OrderStatus::Quoted
                | OrderStatus::OutlineApproval
                | OrderStatus::Drafting
                | OrderStatus::QaReview
                | OrderStatus::ReadyToSend
                | OrderStatus::CompletedAcc
        ) {
            auto_resolve_pending_permissions(
                &mut *tx,
                "order",
                &id,
                PermissionGateType::OrderQuote,
                PermissionStatus::Approved,
                &actor_label,
                approve_note,
            )
            .await?;
        }
        if matches!(
            target_status,
            OrderStatus::Drafting
                | OrderStatus::QaReview
                | OrderStatus::ReadyToSend
                | OrderStatus::CompletedAcc
        ) {
            auto_resolve_pending_permissions(
                &mut *tx,
                "order",
                &id,
                PermissionGateType::OrderOutline,
                PermissionStatus::Approved,
                &actor_label,
                approve_note,
            )
            .await?;
        }
        if matches!(
            target_status,
            OrderStatus::ReadyToSend | OrderStatus::CompletedAcc
        ) {
            auto_resolve_pending_permissions(
                &mut *tx,
                "order",
                &id,
                PermissionGateType::OrderQa,
                PermissionStatus::Approved,
                &actor_label,
                approve_note,
            )
            .await?;
        }
    }

    record_order_activity(
        &mut *tx,
        &id,
        actor_type,
        &actor_id,
        &actor_label,
        if is_rollback {
            "status_reverted"
        } else {
            "status_changed"
        },
        json!({
            "from": old_status.as_str(),
            "to": target_status.as_str(),
            "reason": reason,
            "archived_revision": archived_rev
        }),
    )
    .await?;

    tx.commit().await?;

    Ok(Json(fetch_order_detail(&state, &id).await?))
}

#[utoipa::path(
    get,
    path = "/api/v1/orders/{id}/revisions/{revision_id}/docx",
    tag = "Orders & Docs",
    security(("bearer_auth" = [])),
    params(
        ("id" = String, Path, description = "Order ID"),
        ("revision_id" = String, Path, description = "Order revision ID")
    ),
    responses(
        (status = 200, description = "Download archived revision .docx file"),
        (status = 404, description = "Revision or .docx not found")
    )
)]
pub async fn download_order_revision_docx(
    State(state): State<AppState>,
    principal: Principal,
    Path((id, revision_id)): Path<(String, String)>,
) -> Result<Response, AppError> {
    principal.require_scope(ApiScope::OrdersRead)?;
    let rev: Option<(i64, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT revision_number, generated_docx_key, generated_docx_filename \
         FROM order_revisions WHERE id = ? AND order_id = ?",
    )
    .bind(&revision_id)
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?;

    let (rev_num, docx_key_opt, docx_name_opt) =
        rev.ok_or_else(|| AppError::NotFound("Revisi order tidak ditemukan".to_string()))?;
    let key = docx_key_opt
        .ok_or_else(|| AppError::NotFound("Revisi ini tidak memiliki file .docx".to_string()))?;
    let base_name = docx_name_opt.unwrap_or_else(|| "laporan.docx".to_string());
    let filename = sanitize_ascii_disposition_filename(&format!("v{rev_num}_{base_name}"));

    let bytes = state.storage.get_object(&key).await?;
    let disp = format!("attachment; filename=\"{filename}\"");
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, DOCX_MIME.to_string()),
            (header::CONTENT_DISPOSITION, disp),
        ],
        bytes,
    )
        .into_response())
}

pub(crate) async fn apply_company_intel_to_order(
    state: &AppState,
    order_id: &str,
    scout_request_id: &str,
    company_name: &str,
    intel_block: &str,
    principal: &Principal,
) -> Result<OrderDetailDto, AppError> {
    let existing = fetch_order_row(state, order_id).await?;
    let next_notes =
        crate::scout::splice_company_intel_into_notes(&existing.raw_notes, intel_block);
    let now = Utc::now().to_rfc3339();
    let (actor_type, actor_id, actor_label) = principal.actor_tuple();

    let mut tx = state.pool.begin().await?;
    if next_notes != existing.raw_notes
        && (existing.generated_docx_key.is_some() || existing.qa_report_json.is_some())
    {
        archive_order_revision(
            &mut tx,
            &existing,
            "source_updated",
            Some(&format!(
                "Arsip otomatis sebelum penerapan data Divisi Scout ({company_name})"
            )),
            &actor_label,
            true,
        )
        .await?;
    }

    sqlx::query("UPDATE orders SET raw_notes = ?, updated_at = ? WHERE id = ?")
        .bind(&next_notes)
        .bind(&now)
        .bind(order_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query(
        "UPDATE company_scrape_requests \
         SET applied_to_order_at = ?, applied_by = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(&now)
    .bind(&actor_label)
    .bind(&now)
    .bind(scout_request_id)
    .execute(&mut *tx)
    .await?;

    record_order_activity(
        &mut *tx,
        order_id,
        actor_type,
        &actor_id,
        &actor_label,
        "scout_data_applied",
        json!({
            "scout_request_id": scout_request_id,
            "company_name": company_name
        }),
    )
    .await?;

    tx.commit().await?;

    fetch_order_detail(state, order_id).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_phone_digits_variants() {
        assert_eq!(normalize_phone_digits("0812-3456-7890"), "6281234567890");
        assert_eq!(normalize_phone_digits("+62 812 3456 7890"), "6281234567890");
        assert_eq!(normalize_phone_digits("62081234567890"), "6281234567890");
        assert_eq!(normalize_phone_digits("81234567890"), "6281234567890");
        assert_eq!(normalize_phone_digits("6281234567890"), "6281234567890");
    }

    #[test]
    fn test_mask_client_name_hides_pii() {
        assert_eq!(mask_client_name("Budi Santoso"), "B*** S******");
        assert_eq!(mask_client_name("A"), "A*");
        assert_eq!(mask_client_name("   "), "Klien");
    }
}
