use axum::{response::Html, Json};
use utoipa::{
    openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme},
    Modify, OpenApi,
};

use crate::{
    error::{ErrorBody, ErrorResponse},
    models::{
        ActivityDto, AnonymizationReport, ApiKeyDto, ApiScope, AspectRatio, CarouselDetailDto,
        CarouselDto, CarouselListResponse, CarouselStatus, ChangePasswordRequest, ClaimNextRequest,
        ClaimRequest, CreateApiKeyRequest, CreateApiKeyResponse, CreateCarouselJson,
        CreateResearchIdeaRequest, DecidePermissionRequest, DraftChapter, DraftSubsection,
        ExtractedGuideline, GenerateMarketingReportRequest, HealthResponse, IdeaStatus, IdeaType,
        InstagramConfigSummary, InstagramConnectionDto, InstagramPreflightResponse,
        InstagramPreflightSlideIssue, InstagramQuotaDto, InstagramStatusResponse,
        InstagramWebhookEventDto, LoginRequest, LoginResponse, ManualConnectInstagramRequest,
        ManualConnectInstagramResponse, MarginCm, MarketingAnalysisPoint, MarketingCategoryMetric,
        MarketingContentHighlight, MarketingDailyPoint, MarketingManualMetricsInput,
        MarketingMetricsSnapshot, MarketingOverviewResponse, MarketingReportListResponse,
        MarketingReportStatus, MarketingScheduleStatus, MarketingWeeklyReportDto, MeResponse,
        MessageResponse, MetaDataDeletionResponse, MetaDataDeletionStatusResponse,
        OrderActivityDto, OrderDetailDto, OrderDto, OrderFileDto, OrderListResponse,
        OrderStatsResponse, OrderStatus, OrderStatusCounts, OutlineChapter, OutlineSubsection,
        PackageType, PermissionGateType, PermissionListResponse, PermissionRequestDto,
        PermissionStatus, PublicOrderCreateResponse, PublicOrderReadRequest,
        PublicOrderStatusResponse, PublishCarouselNowRequest, QaChapterCheck, QaChecklistItem,
        QaIssue, QaReport, QuoteBreakdownItem, QuoteEstimate, ReorderSlidesRequest,
        ReportFailedRequest, ReportPublishedRequest, ReportType, ResearchIdeaDto,
        ResearchListResponse, SelectInstagramAccountRequest, SlideDto, StartInstagramOAuthRequest,
        StartInstagramOAuthResponse, StatsResponse, StatusCounts, SubscribeWebhooksRequest,
        UpdateCarouselRequest, UpdateInstagramConfigRequest, UpdateMarketingReportRequest,
        UpdateOrderRequest, UpdateResearchIdeaRequest, UpdateSlideRequest, UploadOrderDocxResponse,
        UploadQaPreviewsResponse, WorkerStageSubmitRequest,
    },
    routes::{api_keys, auth, carousels, instagram, marketing, orders, permissions, research},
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
        title = "diformat.id Dashboard, Orders & Agent API",
        version = "0.3.0",
        description = "API untuk manajemen carousel Instagram diformat.id, Orders & Document Production (PKL/KKN/LPJ), Inbox Permission, Research & Ide, object storage Cloudflare R2, dan orkestrasi agent."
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
        carousels::get_slide_raw,
        carousels::replace_slide_file,
        carousels::reorder_slides,
        carousels::delete_slide,
        carousels::claim_next_carousel,
        carousels::claim_carousel,
        carousels::mark_published,
        carousels::mark_failed,
        carousels::release_carousel,
        carousels::unlock_carousel,
        instagram::get_instagram_status,
        instagram::update_instagram_config,
        instagram::start_instagram_oauth,
        instagram::instagram_oauth_callback,
        instagram::manual_connect_instagram,
        instagram::select_instagram_account,
        instagram::verify_instagram_connection,
        instagram::subscribe_instagram_webhooks,
        instagram::delete_instagram_connection,
        instagram::carousel_instagram_preflight,
        instagram::publish_carousel_now,
        instagram::verify_meta_webhook,
        instagram::receive_meta_webhook,
        instagram::meta_deauthorize_callback,
        instagram::meta_data_deletion_callback,
        instagram::get_meta_data_deletion_status,
        orders::public_create_order,
        orders::public_order_status,
        orders::public_order_read,
        orders::get_order_stats,
        orders::list_orders,
        orders::create_order,
        orders::get_order,
        orders::update_order,
        orders::delete_order,
        orders::add_order_files,
        orders::run_extract_quote,
        orders::run_generate_outline,
        orders::run_build_docx,
        orders::download_order_docx,
        orders::upload_order_docx,
        orders::upload_order_qa_previews,
        orders::submit_worker_stage,
        orders::run_order_qa,
        orders::trigger_order_flywheel,
        research::list_research_ideas,
        research::create_research_idea,
        research::update_research_idea,
        research::delete_research_idea,
        research::promote_research_idea,
        marketing::get_marketing_overview,
        marketing::list_marketing_reports,
        marketing::generate_marketing_report,
        marketing::get_marketing_report,
        marketing::update_marketing_report,
        marketing::delete_marketing_report,
        permissions::list_permissions,
        permissions::decide_permission,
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
        ReportType,
        PackageType,
        OrderStatus,
        MarginCm,
        ExtractedGuideline,
        QuoteBreakdownItem,
        QuoteEstimate,
        OutlineSubsection,
        OutlineChapter,
        DraftSubsection,
        DraftChapter,
        QaIssue,
        QaChapterCheck,
        QaChecklistItem,
        QaReport,
        OrderFileDto,
        OrderActivityDto,
        OrderDto,
        OrderDetailDto,
        OrderListResponse,
        OrderStatusCounts,
        OrderStatsResponse,
        UpdateOrderRequest,
        PublicOrderCreateResponse,
        PublicOrderReadRequest,
        PublicOrderStatusResponse,
        UploadOrderDocxResponse,
        UploadQaPreviewsResponse,
        WorkerStageSubmitRequest,
        IdeaType,
        IdeaStatus,
        AnonymizationReport,
        ResearchIdeaDto,
        ResearchListResponse,
        CreateResearchIdeaRequest,
        UpdateResearchIdeaRequest,
        PermissionGateType,
        PermissionStatus,
        PermissionRequestDto,
        PermissionListResponse,
        DecidePermissionRequest,
        InstagramConfigSummary,
        UpdateInstagramConfigRequest,
        InstagramQuotaDto,
        InstagramConnectionDto,
        InstagramWebhookEventDto,
        InstagramStatusResponse,
        StartInstagramOAuthRequest,
        StartInstagramOAuthResponse,
        ManualConnectInstagramRequest,
        ManualConnectInstagramResponse,
        SelectInstagramAccountRequest,
        SubscribeWebhooksRequest,
        PublishCarouselNowRequest,
        InstagramPreflightSlideIssue,
        InstagramPreflightResponse,
        MetaDataDeletionResponse,
        MetaDataDeletionStatusResponse,
        MarketingReportStatus,
        MarketingCategoryMetric,
        MarketingDailyPoint,
        MarketingMetricsSnapshot,
        MarketingAnalysisPoint,
        MarketingContentHighlight,
        MarketingManualMetricsInput,
        GenerateMarketingReportRequest,
        UpdateMarketingReportRequest,
        MarketingWeeklyReportDto,
        MarketingReportListResponse,
        MarketingScheduleStatus,
        MarketingOverviewResponse,
    )),
    tags(
        (name = "System", description = "Health check"),
        (name = "Auth", description = "Admin login & identity"),
        (name = "API Keys", description = "Scoped Bearer API keys for agents"),
        (name = "Carousels", description = "Carousel CRUD & pipeline queue"),
        (name = "Slides", description = "Multi-slide upload, reorder, alt-text, raw/replace, delete"),
        (name = "Publishing", description = "Agent claim/lease, preflight & Unified Login direct publish"),
        (name = "Instagram Unified Login", description = "Meta Facebook Login for Business (Unified Login) OAuth, SUAT token & account management"),
        (name = "Meta Webhooks", description = "Webhook verification/receiver, deauthorize & data deletion callbacks"),
        (name = "Public Intake", description = "Unauthenticated client order intake & tracking"),
        (name = "Orders & Docs", description = "Document production pipeline, Agent 1/2/3, DOCX builder & Flywheel"),
        (name = "Research & Ide", description = "Anonymized case studies & content research ideas"),
        (name = "Marketing", description = "Divisi Marketing weekly social media summaries, analytics & LLM short notes"),
        (name = "Inbox Permission", description = "Unified Human-in-the-Loop approval inbox")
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
