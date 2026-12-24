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
pub mod openapi;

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
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        _ => "application/octet-stream",
    };

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
        ],
        bytes,
    )
        .into_response())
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
            .expose_headers([axum::http::HeaderName::from_static("x-idempotent-replay")])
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
            .expose_headers([axum::http::HeaderName::from_static("x-idempotent-replay")])
    };

    let max_body = state.config.max_body_bytes;

    let mut router = Router::new()
        .route("/health", get(health))
        .route("/openapi.json", get(openapi::openapi_json))
        .route("/docs", get(openapi::scalar_docs))
        .route("/api/v1/auth/login", post(auth::login))
        .route("/api/v1/auth/me", get(auth::me))
        .route("/api/v1/auth/change-password", post(auth::change_password))
        .route(
            "/api/v1/api-keys",
            get(api_keys::list_api_keys).post(api_keys::create_api_key),
        )
        .route("/api/v1/api-keys/{id}", delete(api_keys::revoke_api_key))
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
