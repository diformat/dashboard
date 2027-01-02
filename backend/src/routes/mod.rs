use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::{header, HeaderValue, Method, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get, patch, post, put},
    Json, Router,
};
use tower_http::{cors::CorsLayer, trace::TraceLayer};

use crate::{error::AppError, models::HealthResponse, storage::StorageClient, AppState};

pub mod api_keys;
pub mod auth;
pub mod carousels;
pub mod instagram;
pub mod marketing;
pub mod openapi;
pub mod orders;
pub mod permissions;
pub mod research;
pub mod scout;
pub mod telegram;
pub mod workplace;

#[utoipa::path(
    get,
    path = "/health",
    tag = "System",
    responses(
        (status = 200, description = "Service healthy", body = HealthResponse)
    )
)]
pub async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".to_string(),
        storage_backend: state.storage.kind_name().to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

async fn serve_local_media(
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> Result<Response, AppError> {
    let StorageClient::Local(ref local) = state.storage else {
        return Err(AppError::NotFound(
            "Local media serving is disabled".to_string(),
        ));
    };

    let bytes = local.read_object(&key).await?;
    let content_type = match key.rsplit('.').next().map(str::to_lowercase).as_deref() {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") | Some("jfif") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("bmp") => "image/bmp",
        Some("avif") => "image/avif",
        Some("docx") => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        Some("pdf") => "application/pdf",
        Some("txt") | Some("md") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    };

    let cache_control = if key.starts_with("orders/") {
        "private, max-age=3600"
    } else {
        "public, max-age=31536000, immutable"
    };

    let mut headers = axum::http::HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(cache_control),
    );
    if !content_type.starts_with("image/") {
        headers.insert(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_static("attachment"),
        );
    }

    Ok((StatusCode::OK, headers, bytes).into_response())
}

pub fn build_router(state: AppState) -> Router {
    let allowed_origins: Vec<HeaderValue> = state
        .config
        .cors_allowed_origins
        .iter()
        .filter_map(|origin| origin.parse::<HeaderValue>().ok())
        .collect();

    let cors = if allowed_origins.iter().any(|o| o == "*") {
        CorsLayer::new()
            .allow_origin(tower_http::cors::Any)
            .allow_methods([
                Method::GET,
                Method::POST,
                Method::PATCH,
                Method::PUT,
                Method::DELETE,
                Method::OPTIONS,
            ])
            .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE, header::ACCEPT])
            .expose_headers([
                axum::http::HeaderName::from_static("x-idempotent-replay"),
                header::CONTENT_DISPOSITION,
                header::RETRY_AFTER,
            ])
    } else {
        CorsLayer::new()
            .allow_origin(allowed_origins)
            .allow_methods([
                Method::GET,
                Method::POST,
                Method::PATCH,
                Method::PUT,
                Method::DELETE,
                Method::OPTIONS,
            ])
            .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE, header::ACCEPT])
            .expose_headers([
                axum::http::HeaderName::from_static("x-idempotent-replay"),
                header::CONTENT_DISPOSITION,
                header::RETRY_AFTER,
            ])
    };

    let max_body = state.config.max_body_bytes;

    let mut router = Router::new()
        .route("/health", get(health))
        .route("/openapi.json", get(openapi::openapi_json))
        .route("/docs", get(openapi::scalar_docs))
        // Auth & API Keys
        .route("/api/v1/auth/login", post(auth::login))
        .route("/api/v1/auth/me", get(auth::me))
        .route("/api/v1/auth/change-password", post(auth::change_password))
        .route(
            "/api/v1/api-keys",
            get(api_keys::list_api_keys).post(api_keys::create_api_key),
        )
        .route("/api/v1/api-keys/{id}", delete(api_keys::revoke_api_key))
        // Carousels
        .route("/api/v1/stats", get(carousels::get_stats))
        .route(
            "/api/v1/carousels",
            get(carousels::list_carousels).post(carousels::create_carousel),
        )
        .route(
            "/api/v1/carousels/claim-next",
            post(carousels::claim_next_carousel),
        )
        .route(
            "/api/v1/carousels/{id}",
            get(carousels::get_carousel)
                .patch(carousels::update_carousel)
                .delete(carousels::delete_carousel),
        )
        .route("/api/v1/carousels/{id}/slides", post(carousels::add_slides))
        .route(
            "/api/v1/carousels/{id}/slides/reorder",
            put(carousels::reorder_slides),
        )
        .route(
            "/api/v1/carousels/{id}/slides/{slide_id}",
            patch(carousels::update_slide).delete(carousels::delete_slide),
        )
        .route(
            "/api/v1/carousels/{id}/slides/{slide_id}/raw",
            get(carousels::get_slide_raw),
        )
        .route(
            "/api/v1/carousels/{id}/slides/{slide_id}/file",
            put(carousels::replace_slide_file),
        )
        .route(
            "/api/v1/carousels/{id}/instagram-preflight",
            get(instagram::carousel_instagram_preflight),
        )
        .route(
            "/api/v1/carousels/{id}/publish-now",
            post(instagram::publish_carousel_now),
        )
        .route(
            "/api/v1/carousels/{id}/claim",
            post(carousels::claim_carousel),
        )
        .route(
            "/api/v1/carousels/{id}/published",
            post(carousels::mark_published),
        )
        .route(
            "/api/v1/carousels/{id}/failed",
            post(carousels::mark_failed),
        )
        .route(
            "/api/v1/carousels/{id}/release",
            post(carousels::release_carousel),
        )
        .route(
            "/api/v1/carousels/{id}/unlock",
            post(carousels::unlock_carousel),
        )
        // Instagram API with Unified Login (Meta 2026)
        .route(
            "/api/v1/integrations/instagram/status",
            get(instagram::get_instagram_status),
        )
        .route(
            "/api/v1/integrations/instagram/config",
            put(instagram::update_instagram_config),
        )
        .route(
            "/api/v1/integrations/instagram/oauth/start",
            post(instagram::start_instagram_oauth),
        )
        .route(
            "/api/v1/integrations/instagram/oauth/callback",
            get(instagram::instagram_oauth_callback),
        )
        .route(
            "/api/v1/integrations/instagram/manual-connect",
            post(instagram::manual_connect_instagram),
        )
        .route(
            "/api/v1/integrations/instagram/select-account",
            post(instagram::select_instagram_account),
        )
        .route(
            "/api/v1/integrations/instagram/connections/{id}/verify",
            post(instagram::verify_instagram_connection),
        )
        .route(
            "/api/v1/integrations/instagram/connections/{id}/subscribe-webhooks",
            post(instagram::subscribe_instagram_webhooks),
        )
        .route(
            "/api/v1/integrations/instagram/connections/{id}",
            delete(instagram::delete_instagram_connection),
        )
        // Telegram Real-time Notifications
        .route(
            "/api/v1/integrations/telegram/status",
            get(telegram::get_telegram_status),
        )
        .route(
            "/api/v1/integrations/telegram/config",
            put(telegram::update_telegram_config),
        )
        .route(
            "/api/v1/integrations/telegram/detect-chats",
            post(telegram::detect_telegram_chats),
        )
        .route(
            "/api/v1/integrations/telegram/test",
            post(telegram::send_telegram_test),
        )
        // Meta Webhooks & App Review Callbacks
        .route(
            "/api/v1/webhooks/meta",
            get(instagram::verify_meta_webhook).post(instagram::receive_meta_webhook),
        )
        .route(
            "/api/v1/webhooks/meta/deauthorize",
            post(instagram::meta_deauthorize_callback),
        )
        .route(
            "/api/v1/webhooks/meta/data-deletion",
            post(instagram::meta_data_deletion_callback),
        )
        .route(
            "/api/v1/webhooks/meta/data-deletion/{code}",
            get(instagram::get_meta_data_deletion_status),
        )
        // Public Client Intake
        .route("/api/v1/public/pricing", get(orders::public_order_pricing))
        .route("/api/v1/public/orders", post(orders::public_create_order))
        .route(
            "/api/v1/public/orders/{order_code}",
            get(orders::public_order_status).post(orders::public_order_read),
        )
        // Orders & Document Production
        .route("/api/v1/orders/stats", get(orders::get_order_stats))
        .route(
            "/api/v1/orders/pricing-config",
            get(orders::get_order_pricing_config).put(orders::update_order_pricing_config),
        )
        .route(
            "/api/v1/orders",
            get(orders::list_orders).post(orders::create_order),
        )
        .route(
            "/api/v1/orders/{id}",
            get(orders::get_order)
                .patch(orders::update_order)
                .delete(orders::delete_order),
        )
        .route("/api/v1/orders/{id}/files", post(orders::add_order_files))
        .route(
            "/api/v1/orders/{id}/files/{file_id}",
            put(orders::replace_order_file).delete(orders::delete_order_file),
        )
        .route(
            "/api/v1/orders/{id}/state",
            post(orders::transition_order_state),
        )
        .route(
            "/api/v1/orders/{id}/revisions/{revision_id}/docx",
            get(orders::download_order_revision_docx),
        )
        .route(
            "/api/v1/orders/{id}/agents/extract-quote",
            post(orders::run_extract_quote),
        )
        .route(
            "/api/v1/orders/{id}/agents/generate-outline",
            post(orders::run_generate_outline),
        )
        .route(
            "/api/v1/orders/{id}/agents/build-docx",
            post(orders::run_build_docx),
        )
        .route(
            "/api/v1/orders/{id}/docx",
            get(orders::download_order_docx).post(orders::upload_order_docx),
        )
        .route(
            "/api/v1/orders/{id}/qa-previews",
            post(orders::upload_order_qa_previews),
        )
        .route(
            "/api/v1/orders/{id}/worker/{stage}",
            post(orders::submit_worker_stage),
        )
        .route(
            "/api/v1/orders/{id}/agents/run-qa",
            post(orders::run_order_qa),
        )
        .route(
            "/api/v1/orders/{id}/flywheel",
            post(orders::trigger_order_flywheel),
        )
        .route(
            "/api/v1/orders/{id}/scout-company",
            post(scout::request_order_company_scout),
        )
        .route(
            "/api/v1/orders/{id}/scout-requests",
            get(scout::list_order_scout_requests),
        )
        // Divisi Scout — Company Intel & Scraper
        .route("/api/v1/scout/stats", get(scout::scout_stats))
        .route(
            "/api/v1/scout/requests",
            get(scout::list_scout_requests).post(scout::create_scout_request),
        )
        .route(
            "/api/v1/scout/requests/claim-next",
            post(scout::claim_next_scout_request),
        )
        .route(
            "/api/v1/scout/requests/{id}",
            get(scout::get_scout_request).delete(scout::delete_scout_request),
        )
        .route(
            "/api/v1/scout/requests/{id}/claim",
            post(scout::claim_scout_request),
        )
        .route(
            "/api/v1/scout/requests/{id}/submit",
            post(scout::submit_scout_result),
        )
        .route(
            "/api/v1/scout/requests/{id}/fail",
            post(scout::fail_scout_request),
        )
        .route(
            "/api/v1/scout/requests/{id}/release",
            post(scout::release_scout_request),
        )
        .route(
            "/api/v1/scout/requests/{id}/run",
            post(scout::run_scout_request),
        )
        .route(
            "/api/v1/scout/requests/{id}/apply-to-order",
            post(scout::apply_scout_to_order),
        )
        // Research & Ide
        .route(
            "/api/v1/research",
            get(research::list_research_ideas).post(research::create_research_idea),
        )
        .route(
            "/api/v1/research/{id}",
            patch(research::update_research_idea).delete(research::delete_research_idea),
        )
        .route(
            "/api/v1/research/{id}/promote",
            post(research::promote_research_idea),
        )
        // Divisi Marketing — Weekly Reports & LLM Analytics
        .route(
            "/api/v1/marketing/overview",
            get(marketing::get_marketing_overview),
        )
        .route(
            "/api/v1/marketing/reports",
            get(marketing::list_marketing_reports),
        )
        .route(
            "/api/v1/marketing/reports/generate",
            post(marketing::generate_marketing_report),
        )
        .route(
            "/api/v1/marketing/reports/{id}",
            get(marketing::get_marketing_report)
                .patch(marketing::update_marketing_report)
                .delete(marketing::delete_marketing_report),
        )
        // Unified Inbox Permission
        .route("/api/v1/permissions", get(permissions::list_permissions))
        .route(
            "/api/v1/permissions/{id}/decide",
            post(permissions::decide_permission),
        )
        // Workplace Note Board (accessible to Executive & all roles)
        .route(
            "/api/v1/workplace/notes",
            get(workplace::list_workplace_notes).post(workplace::create_workplace_note),
        )
        .route(
            "/api/v1/workplace/notes/{id}",
            patch(workplace::update_workplace_note).delete(workplace::delete_workplace_note),
        );

    if matches!(state.storage, StorageClient::Local(_)) {
        router = router.route("/media/{*key}", get(serve_local_media));
    }

    router
        .layer(DefaultBodyLimit::max(max_body))
        .layer(cors)
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
