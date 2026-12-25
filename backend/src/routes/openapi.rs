use axum::{response::Html, Json};
use utoipa::{
    openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme},
    Modify, OpenApi,
};

use crate::{
    error::{ErrorBody, ErrorResponse},
    models::{
        ActivityDto, ApiKeyDto, ApiScope, AspectRatio, CarouselDetailDto, CarouselDto,
        CarouselListResponse, CarouselStatus, ChangePasswordRequest, ClaimNextRequest,
        ClaimRequest, CreateApiKeyRequest, CreateApiKeyResponse, CreateCarouselJson,
        HealthResponse, LoginRequest, LoginResponse, MeResponse, MessageResponse,
        ReorderSlidesRequest, ReportFailedRequest, ReportPublishedRequest, SlideDto, StatsResponse,
        StatusCounts, UpdateCarouselRequest, UpdateSlideRequest,
    },
    routes::{api_keys, auth, carousels},
};

struct BearerAuthAddon;

impl Modify for BearerAuthAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        if let Some(components) = openapi.components.as_mut() {
            components.add_security_scheme(
                "bearer_auth",
                SecurityScheme::Http(
                    HttpBuilder::new()
                        .scheme(HttpAuthScheme::Bearer)
                        .bearer_format("JWT or dfmt_live_* API Key")
                        .description(Some(
                            "Pass either an Admin JWT from /api/v1/auth/login or a scoped API Key (`dfmt_live_...`).",
                        ))
                        .build(),
                ),
            );
        }
    }
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "diformat.id Carousel Dashboard & Agent API",
        version = "0.1.0",
        description = "API untuk manajemen carousel Instagram diformat.id, object storage Cloudflare R2, dan orkestrasi publishing agent dengan Bearer Authentication."
    ),
    modifiers(&BearerAuthAddon),
    paths(
        crate::routes::health,
        auth::login,
        auth::me,
        auth::change_password,
        api_keys::list_api_keys,
        api_keys::create_api_key,
        api_keys::revoke_api_key,
        carousels::get_stats,
        carousels::list_carousels,
        carousels::create_carousel,
        carousels::get_carousel,
        carousels::update_carousel,
        carousels::delete_carousel,
        carousels::add_slides,
        carousels::update_slide,
        carousels::reorder_slides,
        carousels::delete_slide,
        carousels::claim_next_carousel,
        carousels::claim_carousel,
        carousels::mark_published,
        carousels::mark_failed,
        carousels::release_carousel,
        carousels::unlock_carousel,
    ),
    components(schemas(
        ErrorBody,
        ErrorResponse,
        HealthResponse,
        MessageResponse,
        CarouselStatus,
        AspectRatio,
        ApiScope,
        SlideDto,
        ActivityDto,
        CarouselDto,
        CarouselDetailDto,
        CarouselListResponse,
        CreateCarouselJson,
        UpdateCarouselRequest,
        UpdateSlideRequest,
        ReorderSlidesRequest,
        ClaimRequest,
        ClaimNextRequest,
        ReportPublishedRequest,
        ReportFailedRequest,
        StatusCounts,
        StatsResponse,
        LoginRequest,
        LoginResponse,
        MeResponse,
        ChangePasswordRequest,
        CreateApiKeyRequest,
        ApiKeyDto,
        CreateApiKeyResponse,
    )),
    tags(
        (name = "System", description = "Health check"),
        (name = "Auth", description = "Admin login & identity"),
        (name = "API Keys", description = "Scoped Bearer API keys for agents"),
        (name = "Carousels", description = "Carousel CRUD & pipeline queue"),
        (name = "Slides", description = "Multi-slide upload, reorder, alt-text, delete"),
        (name = "Publishing", description = "Agent claim/lease & publish reporting")
    )
)]
pub struct ApiDoc;

pub async fn openapi_json() -> Json<utoipa::openapi::OpenApi> {
    Json(ApiDoc::openapi())
}

pub async fn scalar_docs() -> Html<&'static str> {
    Html(
        r#"<!doctype html>
<html lang="id">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>diformat.id — API Docs</title>
</head>
<body style="margin:0;background:#FAF9F6;">
  <script id="api-reference" data-url="/openapi.json" data-configuration='{"theme":"saturn"}'></script>
  <script src="https://cdn.jsdelivr.net/npm/@scalar/api-reference"></script>
</body>
</html>"#,
    )
}
