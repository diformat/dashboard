use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CarouselStatus {
    Draft,
    InReview,
    Ready,
    Publishing,
    Published,
    Failed,
    Archived,
}

impl CarouselStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            CarouselStatus::Draft => "draft",
            CarouselStatus::InReview => "in_review",
            CarouselStatus::Ready => "ready",
            CarouselStatus::Publishing => "publishing",
            CarouselStatus::Published => "published",
            CarouselStatus::Failed => "failed",
            CarouselStatus::Archived => "archived",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "in_review" => CarouselStatus::InReview,
            "ready" => CarouselStatus::Ready,
            "publishing" => CarouselStatus::Publishing,
            "published" => CarouselStatus::Published,
            "failed" => CarouselStatus::Failed,
            "archived" => CarouselStatus::Archived,
            _ => CarouselStatus::Draft,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "draft" => Some(CarouselStatus::Draft),
            "in_review" => Some(CarouselStatus::InReview),
            "ready" => Some(CarouselStatus::Ready),
            "publishing" => Some(CarouselStatus::Publishing),
            "published" => Some(CarouselStatus::Published),
            "failed" => Some(CarouselStatus::Failed),
            "archived" => Some(CarouselStatus::Archived),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub enum AspectRatio {
    #[serde(rename = "4:5")]
    Portrait4x5,
    #[serde(rename = "1:1")]
    Square1x1,
}

impl AspectRatio {
    pub fn as_str(&self) -> &'static str {
        match self {
            AspectRatio::Portrait4x5 => "4:5",
            AspectRatio::Square1x1 => "1:1",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "1:1" => AspectRatio::Square1x1,
            _ => AspectRatio::Portrait4x5,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "4:5" => Some(AspectRatio::Portrait4x5),
            "1:1" => Some(AspectRatio::Square1x1),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub enum ApiScope {
    #[serde(rename = "carousels:read")]
    CarouselsRead,
    #[serde(rename = "carousels:write")]
    CarouselsWrite,
    #[serde(rename = "carousels:publish")]
    CarouselsPublish,
    #[serde(rename = "orders:read")]
    OrdersRead,
    #[serde(rename = "orders:write")]
    OrdersWrite,
    #[serde(rename = "research:read")]
    ResearchRead,
    #[serde(rename = "research:write")]
    ResearchWrite,
    #[serde(rename = "marketing:read")]
    MarketingRead,
    #[serde(rename = "marketing:write")]
    MarketingWrite,
    #[serde(rename = "scout:read")]
    ScoutRead,
    #[serde(rename = "scout:write")]
    ScoutWrite,
}

impl ApiScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            ApiScope::CarouselsRead => "carousels:read",
            ApiScope::CarouselsWrite => "carousels:write",
            ApiScope::CarouselsPublish => "carousels:publish",
            ApiScope::OrdersRead => "orders:read",
            ApiScope::OrdersWrite => "orders:write",
            ApiScope::ResearchRead => "research:read",
            ApiScope::ResearchWrite => "research:write",
            ApiScope::MarketingRead => "marketing:read",
            ApiScope::MarketingWrite => "marketing:write",
            ApiScope::ScoutRead => "scout:read",
            ApiScope::ScoutWrite => "scout:write",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "carousels:read" => Some(ApiScope::CarouselsRead),
            "carousels:write" => Some(ApiScope::CarouselsWrite),
            "carousels:publish" => Some(ApiScope::CarouselsPublish),
            "orders:read" => Some(ApiScope::OrdersRead),
            "orders:write" => Some(ApiScope::OrdersWrite),
            "research:read" => Some(ApiScope::ResearchRead),
            "research:write" => Some(ApiScope::ResearchWrite),
            "marketing:read" => Some(ApiScope::MarketingRead),
            "marketing:write" => Some(ApiScope::MarketingWrite),
            "scout:read" => Some(ApiScope::ScoutRead),
            "scout:write" => Some(ApiScope::ScoutWrite),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SlideDto {
    pub id: String,
    pub carousel_id: String,
    pub position: i64,
    pub storage_key: String,
    pub url: String,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub width: i64,
    pub height: i64,
    pub alt_text: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ActivityDto {
    pub id: String,
    pub carousel_id: String,
    pub actor_type: String,
    pub actor_id: String,
    pub actor_label: String,
    pub action: String,
    pub details: serde_json::Value,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CarouselDto {
    pub id: String,
    pub external_id: Option<String>,
    pub title: String,
    pub caption: String,
    pub hashtags: Vec<String>,
    pub category: Option<String>,
    pub tags: Vec<String>,
    pub notes: String,
    pub aspect_ratio: AspectRatio,
    pub status: CarouselStatus,
    pub scheduled_at: Option<String>,
    pub locked_by: Option<String>,
    pub locked_until: Option<String>,
    pub ig_post_id: Option<String>,
    pub ig_permalink: Option<String>,
    pub last_error: Option<String>,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
    pub published_at: Option<String>,
    pub slides: Vec<SlideDto>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CarouselDetailDto {
    #[serde(flatten)]
    pub carousel: CarouselDto,
    pub activities: Vec<ActivityDto>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CarouselListResponse {
    pub items: Vec<CarouselDto>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct ListCarouselsQuery {
    /// Single status or comma-separated list (e.g. `ready,failed`)
    pub status: Option<String>,
    /// Case-insensitive search across title, caption, notes, and category
    pub q: Option<String>,
    pub category: Option<String>,
    pub tag: Option<String>,
    /// `"now"` or RFC3339 timestamp. Matches `scheduled_at IS NULL OR scheduled_at <= due_before`.
    pub due_before: Option<String>,
    /// `updated_desc` (default), `scheduled_asc`, or `created_desc`
    pub sort: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateCarouselJson {
    pub external_id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub caption: String,
    #[serde(default)]
    pub hashtags: Vec<String>,
    pub category: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub notes: String,
    pub aspect_ratio: Option<AspectRatio>,
    pub status: Option<CarouselStatus>,
    pub scheduled_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateCarouselRequest {
    pub external_id: Option<Option<String>>,
    pub title: Option<String>,
    pub caption: Option<String>,
    pub hashtags: Option<Vec<String>>,
    pub category: Option<Option<String>>,
    pub tags: Option<Vec<String>>,
    pub notes: Option<String>,
    pub aspect_ratio: Option<AspectRatio>,
    pub status: Option<CarouselStatus>,
    pub scheduled_at: Option<Option<String>>,
    pub ig_post_id: Option<Option<String>>,
    pub ig_permalink: Option<Option<String>>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateSlideRequest {
    pub alt_text: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ReorderSlidesRequest {
    pub slide_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct ClaimRequest {
    pub lease_seconds: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct ClaimNextRequest {
    pub lease_seconds: Option<i64>,
    pub only_due: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ReportPublishedRequest {
    pub ig_post_id: String,
    pub ig_permalink: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ReportFailedRequest {
    pub error: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StatusCounts {
    pub draft: i64,
    pub in_review: i64,
    pub ready: i64,
    pub publishing: i64,
    pub published: i64,
    pub failed: i64,
    pub archived: i64,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StatsResponse {
    pub total_carousels: i64,
    pub total_slides: i64,
    pub total_storage_bytes: i64,
    pub ready_due_count: i64,
    pub stuck_publishing_count: i64,
    pub by_status: StatusCounts,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LoginResponse {
    pub token: String,
    pub token_type: String,
    pub expires_at: String,
    pub username: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MeResponse {
    pub principal_type: String,
    pub id: String,
    pub label: String,
    pub scopes: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateApiKeyRequest {
    pub name: String,
    pub scopes: Vec<ApiScope>,
    pub expires_in_days: Option<i64>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ApiKeyDto {
    pub id: String,
    pub name: String,
    pub key_prefix: String,
    pub scopes: Vec<String>,
    pub created_at: String,
    pub last_used_at: Option<String>,
    pub expires_at: Option<String>,
    pub revoked_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CreateApiKeyResponse {
    pub api_key: ApiKeyDto,
    pub raw_key: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct HealthResponse {
    pub status: String,
    pub storage_backend: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MessageResponse {
    pub message: String,
}

pub fn build_media_url(public_base_url: &str, storage_key: &str) -> String {
    format!(
        "{}/{}",
        public_base_url.trim_end_matches('/'),
        storage_key.trim_start_matches('/')
    )
}

// ============================================================
// Orders & Document Production, Research & Ide, Inbox Permission
// ============================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReportType {
    Pkl,
    Kkn,
    Lpj,
    Lainnya,
}

impl ReportType {
    pub fn as_str(&self) -> &'static str {
        match self {
            ReportType::Pkl => "pkl",
            ReportType::Kkn => "kkn",
            ReportType::Lpj => "lpj",
            ReportType::Lainnya => "lainnya",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            ReportType::Pkl => "PKL",
            ReportType::Kkn => "KKN",
            ReportType::Lpj => "LPJ",
            ReportType::Lainnya => "Lainnya",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "kkn" => ReportType::Kkn,
            "lpj" => ReportType::Lpj,
            "lainnya" => ReportType::Lainnya,
            _ => ReportType::Pkl,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "pkl" => Some(ReportType::Pkl),
            "kkn" => Some(ReportType::Kkn),
            "lpj" => Some(ReportType::Lpj),
            "lainnya" => Some(ReportType::Lainnya),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PackageType {
    PaketRapi,
    PaketLengkap,
}

impl PackageType {
    pub fn as_str(&self) -> &'static str {
        match self {
            PackageType::PaketRapi => "paket_rapi",
            PackageType::PaketLengkap => "paket_lengkap",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            PackageType::PaketRapi => "Paket Rapi",
            PackageType::PaketLengkap => "Paket Lengkap",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "paket_lengkap" => PackageType::PaketLengkap,
            _ => PackageType::PaketRapi,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().replace([' ', '-'], "_").as_str() {
            "paket_rapi" | "rapi" => Some(PackageType::PaketRapi),
            "paket_lengkap" | "lengkap" => Some(PackageType::PaketLengkap),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OrderStatus {
    IntakePending,
    Quoted,
    OutlineApproval,
    Drafting,
    QaReview,
    ReadyToSend,
    CompletedAcc,
}

impl OrderStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            OrderStatus::IntakePending => "intake_pending",
            OrderStatus::Quoted => "quoted",
            OrderStatus::OutlineApproval => "outline_approval",
            OrderStatus::Drafting => "drafting",
            OrderStatus::QaReview => "qa_review",
            OrderStatus::ReadyToSend => "ready_to_send",
            OrderStatus::CompletedAcc => "completed_acc",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "quoted" => OrderStatus::Quoted,
            "outline_approval" => OrderStatus::OutlineApproval,
            "drafting" => OrderStatus::Drafting,
            "qa_review" => OrderStatus::QaReview,
            "ready_to_send" => OrderStatus::ReadyToSend,
            "completed_acc" => OrderStatus::CompletedAcc,
            _ => OrderStatus::IntakePending,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "intake_pending" => Some(OrderStatus::IntakePending),
            "quoted" => Some(OrderStatus::Quoted),
            "outline_approval" => Some(OrderStatus::OutlineApproval),
            "drafting" => Some(OrderStatus::Drafting),
            "qa_review" => Some(OrderStatus::QaReview),
            "ready_to_send" => Some(OrderStatus::ReadyToSend),
            "completed_acc" => Some(OrderStatus::CompletedAcc),
            _ => None,
        }
    }

    pub fn stage_index(&self) -> usize {
        match self {
            OrderStatus::IntakePending => 0,
            OrderStatus::Quoted => 1,
            OrderStatus::OutlineApproval => 2,
            OrderStatus::Drafting => 3,
            OrderStatus::QaReview => 4,
            OrderStatus::ReadyToSend => 5,
            OrderStatus::CompletedAcc => 6,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MarginCm {
    pub top: f64,
    pub left: f64,
    pub bottom: f64,
    pub right: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ExtractedGuideline {
    pub margin_cm: MarginCm,
    pub paper_size: String,
    pub font_family: String,
    pub font_size: f64,
    pub line_spacing: f64,
    pub roman_sections: Vec<String>,
    pub arabic_start_chapter: String,
    pub required_chapters: Vec<String>,
    pub missing_materials: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct QuoteBreakdownItem {
    pub label: String,
    pub amount_idr: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct QuoteEstimate {
    pub base_price_idr: i64,
    pub estimated_pages: i64,
    pub urgency_level: String,
    pub urgency_multiplier: f64,
    pub urgency_fee_idr: i64,
    pub complexity_fee_idr: i64,
    pub total_price_idr: i64,
    pub breakdown: Vec<QuoteBreakdownItem>,
    pub rationale: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OutlineSubsection {
    pub title: String,
    pub bullet_points: Vec<String>,
    pub needs_confirmation_items: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OutlineChapter {
    pub number: usize,
    pub title: String,
    pub numbering_type: String,
    pub subsections: Vec<OutlineSubsection>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DraftSubsection {
    pub title: String,
    pub paragraphs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DraftChapter {
    pub number: usize,
    pub title: String,
    pub numbering_type: String,
    pub subsections: Vec<DraftSubsection>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct QaIssue {
    pub location: String,
    pub issue: String,
    pub suggestion: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct QaChapterCheck {
    pub required_chapter: String,
    pub present: bool,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct QaChecklistItem {
    pub label: String,
    pub passed: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct QaReport {
    pub score: i64,
    pub passed: bool,
    pub typos: Vec<QaIssue>,
    pub term_consistency: Vec<QaIssue>,
    pub chapter_completeness: Vec<QaChapterCheck>,
    pub confirmation_markers: Vec<QaIssue>,
    pub checklist: Vec<QaChecklistItem>,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OrderFileDto {
    pub id: String,
    pub order_id: String,
    pub file_kind: String,
    pub storage_key: String,
    pub url: String,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OrderActivityDto {
    pub id: String,
    pub order_id: String,
    pub actor_type: String,
    pub actor_id: String,
    pub actor_label: String,
    pub action: String,
    pub details: serde_json::Value,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OrderDto {
    pub id: String,
    pub order_code: String,
    pub client_name: String,
    pub client_wa: String,
    pub major: String,
    pub institution_name: String,
    pub report_type: ReportType,
    pub package_type: PackageType,
    pub deadline_at: String,
    pub status: OrderStatus,
    pub raw_notes: String,
    pub guideline_text: String,
    pub raw_docx_extracted_text: String,
    pub extracted_guideline: Option<ExtractedGuideline>,
    pub quote_estimate: Option<QuoteEstimate>,
    pub wa_reply_draft: Option<String>,
    pub outline: Option<Vec<OutlineChapter>>,
    pub draft_sections: Option<Vec<DraftChapter>>,
    pub generated_docx_filename: Option<String>,
    pub generated_docx_size_bytes: Option<i64>,
    pub qa_report: Option<QaReport>,
    pub flywheel_idea_id: Option<String>,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
    pub completed_at: Option<String>,
    pub files: Vec<OrderFileDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OrderRevisionFileMeta {
    pub id: String,
    pub file_kind: String,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OrderRevisionPreviewFile {
    pub filename: String,
    pub storage_key: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OrderRevisionDto {
    pub id: String,
    pub order_id: String,
    pub revision_number: i64,
    pub trigger_event: String,
    pub status_at_snapshot: OrderStatus,
    pub note: Option<String>,
    pub raw_notes_snapshot: String,
    pub guideline_text_snapshot: String,
    pub raw_docx_extracted_text_snapshot: String,
    pub client_files: Vec<OrderRevisionFileMeta>,
    pub draft_sections: Option<Vec<DraftChapter>>,
    pub generated_docx_filename: Option<String>,
    pub generated_docx_size_bytes: Option<i64>,
    pub qa_report: Option<QaReport>,
    pub qa_preview_files: Vec<OrderRevisionPreviewFile>,
    pub created_by: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FollowupMissingItemDto {
    pub id: String,
    pub label: String,
    pub source_kind: String,
    pub source_label: String,
    pub origin_revision: Option<i64>,
    pub resolved: bool,
    pub resolved_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FollowupMissingSummaryDto {
    pub source_mode: String,
    pub source_revision_number: Option<i64>,
    pub pending_count: usize,
    pub resolved_count: usize,
    pub items: Vec<FollowupMissingItemDto>,
    pub wa_followup_text: Option<String>,
}

// ---------- Divisi Scout (Company Intel & Scraper) ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScoutRequestStatus {
    Pending,
    InProgress,
    Completed,
    Failed,
}

impl ScoutRequestStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            ScoutRequestStatus::Pending => "pending",
            ScoutRequestStatus::InProgress => "in_progress",
            ScoutRequestStatus::Completed => "completed",
            ScoutRequestStatus::Failed => "failed",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "in_progress" => ScoutRequestStatus::InProgress,
            "completed" => ScoutRequestStatus::Completed,
            "failed" => ScoutRequestStatus::Failed,
            _ => ScoutRequestStatus::Pending,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "pending" => Some(ScoutRequestStatus::Pending),
            "in_progress" | "in-progress" => Some(ScoutRequestStatus::InProgress),
            "completed" => Some(ScoutRequestStatus::Completed),
            "failed" => Some(ScoutRequestStatus::Failed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ScoutSourceDto {
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub snippet: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct CompanyProfileDto {
    pub official_name: String,
    #[serde(default)]
    pub industry: Option<String>,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub city: Option<String>,
    #[serde(default)]
    pub website: Option<String>,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub founded_year: Option<String>,
    #[serde(default)]
    pub overview: Option<String>,
    #[serde(default)]
    pub vision: Option<String>,
    #[serde(default)]
    pub mission: Vec<String>,
    #[serde(default)]
    pub products_services: Vec<String>,
    #[serde(default)]
    pub org_structure: Option<String>,
    #[serde(default)]
    pub operating_hours: Option<String>,
    #[serde(default)]
    pub additional_facts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CompanyScrapeRequestDto {
    pub id: String,
    pub order_id: Option<String>,
    pub order_code: Option<String>,
    pub company_name: String,
    pub company_url: Option<String>,
    pub location_hint: Option<String>,
    pub focus_fields: Vec<String>,
    pub request_notes: String,
    pub status: ScoutRequestStatus,
    pub priority: String,
    pub requested_by_type: String,
    pub requested_by_id: String,
    pub requested_by_label: String,
    pub locked_by: Option<String>,
    pub locked_until: Option<String>,
    pub result_profile: Option<CompanyProfileDto>,
    pub result_summary: Option<String>,
    pub sources: Vec<ScoutSourceDto>,
    pub raw_excerpt: Option<String>,
    pub scrape_method: Option<String>,
    pub llm_used: bool,
    pub last_error: Option<String>,
    pub applied_to_order_at: Option<String>,
    pub applied_by: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub completed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ScoutStatsResponse {
    pub total: i64,
    pub pending: i64,
    pub in_progress: i64,
    pub completed: i64,
    pub failed: i64,
    pub applied_count: i64,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ScoutRequestListResponse {
    pub items: Vec<CompanyScrapeRequestDto>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct ListScoutRequestsQuery {
    pub status: Option<String>,
    pub order_id: Option<String>,
    pub q: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateScoutRequestPayload {
    pub order_id: Option<String>,
    pub company_name: String,
    pub company_url: Option<String>,
    pub location_hint: Option<String>,
    #[serde(default)]
    pub focus_fields: Vec<String>,
    pub request_notes: Option<String>,
    pub priority: Option<String>,
    pub run_immediately: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct OrderScoutRequestPayload {
    pub company_name: Option<String>,
    pub company_url: Option<String>,
    pub location_hint: Option<String>,
    #[serde(default)]
    pub focus_fields: Vec<String>,
    pub request_notes: Option<String>,
    pub priority: Option<String>,
    pub run_immediately: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct ClaimScoutRequest {
    pub lease_seconds: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SubmitScoutResultRequest {
    pub result_profile: CompanyProfileDto,
    pub result_summary: Option<String>,
    #[serde(default)]
    pub sources: Vec<ScoutSourceDto>,
    pub raw_excerpt: Option<String>,
    pub scrape_method: Option<String>,
    pub llm_used: Option<bool>,
    pub apply_to_order: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct FailScoutRequest {
    pub error: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OrderDetailDto {
    #[serde(flatten)]
    pub order: OrderDto,
    pub activities: Vec<OrderActivityDto>,
    pub pending_permissions: Vec<PermissionRequestDto>,
    pub revisions: Vec<OrderRevisionDto>,
    pub followup_missing: FollowupMissingSummaryDto,
    pub scout_requests: Vec<CompanyScrapeRequestDto>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ApplyScoutToOrderResponse {
    pub request: CompanyScrapeRequestDto,
    pub order: OrderDetailDto,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OrderListResponse {
    pub items: Vec<OrderDto>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OrderStatusCounts {
    pub intake_pending: i64,
    pub quoted: i64,
    pub outline_approval: i64,
    pub drafting: i64,
    pub qa_review: i64,
    pub ready_to_send: i64,
    pub completed_acc: i64,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OrderStatsResponse {
    pub total_orders: i64,
    pub due_soon_count: i64,
    pub completed_revenue_idr: i64,
    pub by_status: OrderStatusCounts,
}

#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct ListOrdersQuery {
    pub status: Option<String>,
    pub report_type: Option<String>,
    pub q: Option<String>,
    pub sort: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateOrderRequest {
    pub client_name: Option<String>,
    pub client_wa: Option<String>,
    pub major: Option<String>,
    pub institution_name: Option<String>,
    pub report_type: Option<ReportType>,
    pub package_type: Option<PackageType>,
    pub deadline_at: Option<String>,
    pub status: Option<OrderStatus>,
    pub raw_notes: Option<String>,
    pub guideline_text: Option<String>,
    pub extracted_guideline: Option<ExtractedGuideline>,
    pub quote_estimate: Option<QuoteEstimate>,
    pub sync_wa_reply_draft: Option<bool>,
    pub wa_reply_draft: Option<String>,
    pub outline: Option<Vec<OutlineChapter>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OrderPricingConfig {
    pub paket_rapi_base_idr: i64,
    pub paket_lengkap_base_idr: i64,
    pub base_pages_included: i64,
    pub extra_page_step: i64,
    pub extra_page_fee_idr: i64,
    pub base_chapters_included: i64,
    pub extra_chapter_fee_idr: i64,
    pub express_max_hours: i64,
    pub express_multiplier: f64,
    pub priority_max_hours: i64,
    pub priority_multiplier: f64,
    pub rounding_unit_idr: i64,
}

impl Default for OrderPricingConfig {
    fn default() -> Self {
        Self {
            paket_rapi_base_idr: 45_000,
            paket_lengkap_base_idr: 120_000,
            base_pages_included: 20,
            extra_page_step: 10,
            extra_page_fee_idr: 15_000,
            base_chapters_included: 5,
            extra_chapter_fee_idr: 10_000,
            express_max_hours: 24,
            express_multiplier: 0.50,
            priority_max_hours: 72,
            priority_multiplier: 0.25,
            rounding_unit_idr: 1_000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OrderPricingConfigResponse {
    #[serde(flatten)]
    pub config: OrderPricingConfig,
    pub is_custom: bool,
    pub updated_by: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateOrderPricingConfigRequest {
    pub paket_rapi_base_idr: Option<i64>,
    pub paket_lengkap_base_idr: Option<i64>,
    pub base_pages_included: Option<i64>,
    pub extra_page_step: Option<i64>,
    pub extra_page_fee_idr: Option<i64>,
    pub base_chapters_included: Option<i64>,
    pub extra_chapter_fee_idr: Option<i64>,
    pub express_max_hours: Option<i64>,
    pub express_multiplier: Option<f64>,
    pub priority_max_hours: Option<i64>,
    pub priority_multiplier: Option<f64>,
    pub rounding_unit_idr: Option<i64>,
    pub reset_to_default: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PublicPricingResponse {
    pub paket_rapi_base_idr: i64,
    pub paket_lengkap_base_idr: i64,
    pub base_pages_included: i64,
    pub extra_page_step: i64,
    pub extra_page_fee_idr: i64,
    pub base_chapters_included: i64,
    pub extra_chapter_fee_idr: i64,
    pub express_max_hours: i64,
    pub express_multiplier: f64,
    pub priority_max_hours: i64,
    pub priority_multiplier: f64,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct TransitionOrderStateRequest {
    pub target_status: OrderStatus,
    pub reason: Option<String>,
    pub archive_snapshot: Option<bool>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PublicOrderCreateResponse {
    pub order_code: String,
    pub status: OrderStatus,
    pub report_type: ReportType,
    pub package_type: PackageType,
    pub deadline_at: String,
    pub estimated_total_idr: Option<i64>,
    pub urgency_level: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct PublicOrderStatusQuery {
    pub phone: Option<String>,
    pub whatsapp: Option<String>,
    pub client_wa: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct PublicOrderReadRequest {
    #[serde(alias = "whatsapp", alias = "client_wa")]
    pub phone: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PublicOrderStatusResponse {
    pub order_code: String,
    pub client_name_masked: String,
    pub status: OrderStatus,
    pub status_label: String,
    pub status_description: String,
    pub progress_percent: u8,
    pub report_type: ReportType,
    pub package_type: PackageType,
    pub deadline_at: String,
    pub estimated_total_idr: Option<i64>,
    pub urgency_level: Option<String>,
    pub estimated_pages: Option<i64>,
    pub outline_chapters: Vec<String>,
    pub qa_score: Option<i64>,
    pub needs_client_confirmation_count: usize,
    pub has_docx: bool,
    pub generated_docx_filename: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub completed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct UploadOrderDocxResponse {
    pub order_id: String,
    pub filename: String,
    pub size_bytes: i64,
    pub storage_key: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct UploadQaPreviewsResponse {
    pub order_id: String,
    pub count: usize,
    pub preview_urls: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct WorkerStageSubmitRequest {
    pub stage: Option<String>,
    pub title: Option<String>,
    pub summary: Option<String>,
    pub agent_identity: Option<String>,
    pub extracted_guideline: Option<ExtractedGuideline>,
    pub quote_estimate: Option<QuoteEstimate>,
    pub wa_reply_draft: Option<String>,
    pub outline: Option<Vec<OutlineChapter>>,
    pub draft_sections: Option<Vec<DraftChapter>>,
    pub qa_report: Option<QaReport>,
    pub build_version: Option<String>,
    pub missing_items_wa: Option<String>,
    #[serde(default)]
    pub preview_urls: Vec<String>,
}

// ---------- Research & Ide ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum IdeaType {
    BeforeAfter,
    Tutorial,
}

impl IdeaType {
    pub fn as_str(&self) -> &'static str {
        match self {
            IdeaType::BeforeAfter => "before_after",
            IdeaType::Tutorial => "tutorial",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "tutorial" => IdeaType::Tutorial,
            _ => IdeaType::BeforeAfter,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "before_after" | "before-after" => Some(IdeaType::BeforeAfter),
            "tutorial" => Some(IdeaType::Tutorial),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum IdeaStatus {
    Pending,
    Approved,
    Rejected,
    Promoted,
}

impl IdeaStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            IdeaStatus::Pending => "pending",
            IdeaStatus::Approved => "approved",
            IdeaStatus::Rejected => "rejected",
            IdeaStatus::Promoted => "promoted",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "approved" => IdeaStatus::Approved,
            "rejected" => IdeaStatus::Rejected,
            "promoted" => IdeaStatus::Promoted,
            _ => IdeaStatus::Pending,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "pending" => Some(IdeaStatus::Pending),
            "approved" => Some(IdeaStatus::Approved),
            "rejected" => Some(IdeaStatus::Rejected),
            "promoted" => Some(IdeaStatus::Promoted),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AnonymizationReport {
    pub scrubbed_categories: Vec<String>,
    pub replacements_count: usize,
    pub pii_verified_clean: bool,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ResearchIdeaDto {
    pub id: String,
    pub source_type: String,
    pub source_order_id: Option<String>,
    pub idea_type: IdeaType,
    pub title: String,
    pub hook: String,
    pub angle: String,
    pub outline_points: Vec<String>,
    pub target_category: Option<String>,
    pub tags: Vec<String>,
    pub status: IdeaStatus,
    pub promoted_carousel_id: Option<String>,
    pub anonymization_report: Option<AnonymizationReport>,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ResearchListResponse {
    pub items: Vec<ResearchIdeaDto>,
    pub total: i64,
}

#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct ListResearchQuery {
    pub status: Option<String>,
    pub idea_type: Option<String>,
    pub q: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateResearchIdeaRequest {
    pub idea_type: IdeaType,
    pub title: String,
    #[serde(default)]
    pub hook: String,
    #[serde(default)]
    pub angle: String,
    #[serde(default)]
    pub outline_points: Vec<String>,
    pub target_category: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub source_type: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateResearchIdeaRequest {
    pub idea_type: Option<IdeaType>,
    pub title: Option<String>,
    pub hook: Option<String>,
    pub angle: Option<String>,
    pub outline_points: Option<Vec<String>>,
    pub target_category: Option<Option<String>>,
    pub tags: Option<Vec<String>>,
    pub status: Option<IdeaStatus>,
}

// ---------- Inbox Permission ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PermissionGateType {
    OrderQuote,
    OrderOutline,
    OrderQa,
    ResearchIdea,
    CarouselPublish,
    MarketingWeeklyReport,
}

impl PermissionGateType {
    pub fn as_str(&self) -> &'static str {
        match self {
            PermissionGateType::OrderQuote => "order_quote",
            PermissionGateType::OrderOutline => "order_outline",
            PermissionGateType::OrderQa => "order_qa",
            PermissionGateType::ResearchIdea => "research_idea",
            PermissionGateType::CarouselPublish => "carousel_publish",
            PermissionGateType::MarketingWeeklyReport => "marketing_weekly_report",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "order_outline" => PermissionGateType::OrderOutline,
            "order_qa" => PermissionGateType::OrderQa,
            "research_idea" => PermissionGateType::ResearchIdea,
            "carousel_publish" => PermissionGateType::CarouselPublish,
            "marketing_weekly_report" => PermissionGateType::MarketingWeeklyReport,
            _ => PermissionGateType::OrderQuote,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PermissionStatus {
    Pending,
    Approved,
    Rejected,
}

impl PermissionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            PermissionStatus::Pending => "pending",
            PermissionStatus::Approved => "approved",
            PermissionStatus::Rejected => "rejected",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "approved" => PermissionStatus::Approved,
            "rejected" => PermissionStatus::Rejected,
            _ => PermissionStatus::Pending,
        }
    }
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PermissionRequestDto {
    pub id: String,
    pub gate_type: PermissionGateType,
    pub entity_type: String,
    pub entity_id: String,
    pub title: String,
    pub summary: String,
    pub payload: serde_json::Value,
    pub status: PermissionStatus,
    pub decision_note: Option<String>,
    pub decided_by: Option<String>,
    pub decided_at: Option<String>,
    pub created_by: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PermissionListResponse {
    pub items: Vec<PermissionRequestDto>,
    pub pending_count: i64,
    pub total: i64,
}

#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct ListPermissionsQuery {
    pub status: Option<String>,
    pub gate_type: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct DecidePermissionRequest {
    /// `"approve"` or `"reject"`
    pub decision: String,
    pub note: Option<String>,
}

// ============================================================
// Instagram API with Unified Login (Meta 2026) & Webhooks
// ============================================================

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstagramConfigSummary {
    pub configured: bool,
    pub missing_env_vars: Vec<String>,
    pub graph_version: String,
    pub graph_host: String,
    pub login_type: String,
    pub has_app_id: bool,
    pub has_app_secret: bool,
    pub has_config_id: bool,
    pub has_webhook_verify_token: bool,
    pub app_id: Option<String>,
    pub unified_login_config_id: Option<String>,
    pub webhook_verify_token: Option<String>,
    pub has_db_overrides: bool,
    pub oauth_redirect_uri: Option<String>,
    pub configured_permissions: Vec<String>,
    pub allow_insecure_media_urls: bool,
    pub frontend_base_url: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateInstagramConfigRequest {
    pub app_id: Option<String>,
    pub app_secret: Option<String>,
    pub clear_app_secret: Option<bool>,
    pub unified_login_config_id: Option<String>,
    pub oauth_redirect_uri: Option<String>,
    pub webhook_verify_token: Option<String>,
    pub regenerate_webhook_verify_token: Option<bool>,
    pub frontend_base_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstagramQuotaDto {
    pub quota_usage: i64,
    pub quota_total: Option<i64>,
    pub quota_duration_seconds: Option<i64>,
    pub remaining: Option<i64>,
    pub checked_at: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstagramConnectionDto {
    pub id: String,
    pub ig_account_id: String,
    pub username: Option<String>,
    pub name: Option<String>,
    pub profile_picture_url: Option<String>,
    pub followers_count: Option<i64>,
    pub media_count: Option<i64>,
    pub login_mode: String,
    pub token_type: String,
    pub token_expires_at: Option<String>,
    pub client_business_id: Option<String>,
    pub system_user_id: Option<String>,
    pub config_id: Option<String>,
    pub granted_scopes: Vec<String>,
    pub permissions_source: String,
    pub status: String,
    pub is_active: bool,
    pub webhook_subscribed: bool,
    pub webhook_fields: Vec<String>,
    pub webhook_checked_at: Option<String>,
    pub last_error: Option<String>,
    pub last_verified_at: Option<String>,
    pub connected_by: String,
    pub connected_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstagramWebhookEventDto {
    pub id: String,
    pub object_type: String,
    pub ig_account_id: Option<String>,
    pub field: Option<String>,
    pub summary: String,
    pub received_at: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstagramStatusResponse {
    pub config: InstagramConfigSummary,
    pub connections: Vec<InstagramConnectionDto>,
    pub active_connection_id: Option<String>,
    pub quota: Option<InstagramQuotaDto>,
    pub quota_error: Option<String>,
    pub recent_webhook_events: Vec<InstagramWebhookEventDto>,
}

#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct InstagramStatusQuery {
    pub include_quota: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct StartInstagramOAuthRequest {
    pub return_url: Option<String>,
    pub rerequest: Option<bool>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StartInstagramOAuthResponse {
    pub authorization_url: String,
    pub state: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ManualConnectInstagramRequest {
    pub access_token: String,
    pub config_id: Option<String>,
    pub preferred_ig_account_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ManualConnectInstagramResponse {
    pub discovered_count: usize,
    pub connections: Vec<InstagramConnectionDto>,
    pub active_connection_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SelectInstagramAccountRequest {
    pub connection_id: String,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct SubscribeWebhooksRequest {
    pub fields: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct PublishCarouselNowRequest {
    pub check_quota: Option<bool>,
    #[serde(default)]
    pub async_mode: Option<bool>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstagramPreflightSlideIssue {
    pub slide_id: String,
    pub position: i64,
    pub filename: String,
    pub mime_type: String,
    pub url: String,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstagramPreflightResponse {
    pub ready_to_publish: bool,
    pub has_active_connection: bool,
    pub active_account_id: Option<String>,
    pub active_username: Option<String>,
    pub connection_status: Option<String>,
    pub caption_length: usize,
    pub max_caption_length: usize,
    pub slide_count: usize,
    pub max_slides: usize,
    pub is_single_image: bool,
    pub non_jpeg_slide_ids: Vec<String>,
    pub blocking_issues: Vec<String>,
    pub warnings: Vec<String>,
    pub slide_issues: Vec<InstagramPreflightSlideIssue>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MetaDataDeletionResponse {
    pub url: String,
    pub confirmation_code: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MetaDataDeletionStatusResponse {
    pub confirmation_code: String,
    pub status: String,
    pub affected_connections: i64,
    pub requested_at: String,
    pub completed_at: String,
}

// ============================================================
// Divisi Marketing — Weekly Social Media Reports & LLM Analytics
// ============================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MarketingReportStatus {
    Submitted,
    Acknowledged,
    RevisionRequested,
}

impl MarketingReportStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            MarketingReportStatus::Submitted => "submitted",
            MarketingReportStatus::Acknowledged => "acknowledged",
            MarketingReportStatus::RevisionRequested => "revision_requested",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "acknowledged" => MarketingReportStatus::Acknowledged,
            "revision_requested" => MarketingReportStatus::RevisionRequested,
            _ => MarketingReportStatus::Submitted,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MarketingCategoryMetric {
    pub category: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MarketingDailyPoint {
    pub date: String,
    pub label: String,
    pub posts_published: i64,
    pub orders_received: i64,
    pub interactions: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct MarketingMetricsSnapshot {
    pub posts_published: i64,
    pub posts_created: i64,
    pub carousels_ready: i64,
    pub carousels_in_review: i64,
    pub carousels_failed: i64,
    pub research_ideas_created: i64,
    pub orders_incoming: i64,
    pub orders_completed: i64,
    pub orders_revenue_idr: i64,
    pub followers_total: Option<i64>,
    pub followers_delta: Option<i64>,
    pub reach: Option<i64>,
    pub impressions: Option<i64>,
    pub profile_visits: Option<i64>,
    pub likes: i64,
    pub comments: i64,
    pub saves: i64,
    pub shares: i64,
    pub dm_inquiries: i64,
    pub engagement_rate_pct: f64,
    pub top_post_title: Option<String>,
    pub top_post_permalink: Option<String>,
    pub category_breakdown: Vec<MarketingCategoryMetric>,
    pub daily_trend: Vec<MarketingDailyPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MarketingAnalysisPoint {
    pub area: String,
    pub finding: String,
    /// `"positive"`, `"neutral"`, or `"warning"`
    pub impact: String,
    pub metric_highlight: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MarketingContentHighlight {
    pub title: String,
    pub format: String,
    pub metric_label: String,
    pub insight: String,
    pub permalink: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct MarketingManualMetricsInput {
    pub followers_total: Option<i64>,
    pub followers_delta: Option<i64>,
    pub reach: Option<i64>,
    pub impressions: Option<i64>,
    pub profile_visits: Option<i64>,
    pub likes: Option<i64>,
    pub comments: Option<i64>,
    pub saves: Option<i64>,
    pub shares: Option<i64>,
    pub dm_inquiries: Option<i64>,
    pub extra_notes: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct GenerateMarketingReportRequest {
    pub period_start: Option<String>,
    pub period_end: Option<String>,
    /// `"all"`, `"instagram"`, `"tiktok"`, or `"threads"`
    pub channel: Option<String>,
    pub custom_focus: Option<String>,
    pub manual_metrics: Option<MarketingManualMetricsInput>,
    pub notify_inbox: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateMarketingReportRequest {
    pub status: Option<MarketingReportStatus>,
    pub executive_note: Option<Option<String>>,
    pub short_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MarketingWeeklyReportDto {
    pub id: String,
    pub week_label: String,
    pub period_start: String,
    pub period_end: String,
    pub channel: String,
    pub title: String,
    pub executive_summary: String,
    pub short_note: String,
    pub metrics: MarketingMetricsSnapshot,
    pub analysis_points: Vec<MarketingAnalysisPoint>,
    pub action_items: Vec<String>,
    pub top_content: Vec<MarketingContentHighlight>,
    pub data_source: String,
    pub llm_used: bool,
    pub llm_model: Option<String>,
    pub custom_focus: Option<String>,
    pub status: MarketingReportStatus,
    pub executive_note: Option<String>,
    pub acknowledged_by: Option<String>,
    pub acknowledged_at: Option<String>,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MarketingReportListResponse {
    pub items: Vec<MarketingWeeklyReportDto>,
    pub total: i64,
}

#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct ListMarketingReportsQuery {
    pub channel: Option<String>,
    pub status: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MarketingScheduleStatus {
    pub enabled: bool,
    pub weekday: String,
    pub hour_utc: u32,
    pub wib_label: String,
    pub current_week_label: String,
    pub has_current_week_report: bool,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MarketingOverviewResponse {
    pub llm_configured: bool,
    pub llm_model: String,
    pub instagram_connected: bool,
    pub instagram_username: Option<String>,
    pub live_period_start: String,
    pub live_period_end: String,
    pub live_metrics: MarketingMetricsSnapshot,
    pub schedule: MarketingScheduleStatus,
    pub total_reports: i64,
    pub unacknowledged_count: i64,
    pub latest_report: Option<MarketingWeeklyReportDto>,
}

// ============================================================
// Workplace Note Board (shared across Executive & all divisions)
// ============================================================

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WorkplaceNoteDto {
    pub id: String,
    pub content: String,
    pub author_role: String,
    pub author_label: String,
    pub color: String,
    pub pinned: bool,
    pub created_by_type: String,
    pub created_by_id: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WorkplaceNoteListResponse {
    pub items: Vec<WorkplaceNoteDto>,
    pub total: i64,
    pub max_board_slots: i64,
}

#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
pub struct ListWorkplaceNotesQuery {
    pub limit: Option<i64>,
    pub include_unpinned: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateWorkplaceNoteRequest {
    pub content: String,
    pub author_role: Option<String>,
    pub author_label: Option<String>,
    pub color: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateWorkplaceNoteRequest {
    pub content: Option<String>,
    pub author_role: Option<String>,
    pub author_label: Option<String>,
    pub color: Option<String>,
    pub pinned: Option<bool>,
}

// ============================================================
// Telegram Real-time Notifications
// ============================================================

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TelegramStatusResponse {
    pub configured: bool,
    pub enabled: bool,
    pub has_bot_token: bool,
    pub bot_token_masked: Option<String>,
    pub bot_username: Option<String>,
    pub chat_ids: Vec<String>,
    pub notify_gates: Vec<String>,
    pub notify_workplace_notes: bool,
    pub notify_instagram_publish: bool,
    pub dashboard_base_url: Option<String>,
    pub has_db_overrides: bool,
    pub last_sent_at: Option<String>,
    pub last_error: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateTelegramConfigRequest {
    pub enabled: Option<bool>,
    pub bot_token: Option<String>,
    pub clear_bot_token: Option<bool>,
    pub chat_ids: Option<Vec<String>>,
    pub notify_gates: Option<Vec<String>>,
    pub notify_workplace_notes: Option<bool>,
    pub notify_instagram_publish: Option<bool>,
    pub dashboard_base_url: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct DetectTelegramChatsRequest {
    pub bot_token: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TelegramDetectedChat {
    pub chat_id: String,
    pub chat_type: String,
    pub title: String,
    pub username: Option<String>,
    pub last_message_preview: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TelegramDetectChatsResponse {
    pub bot_username: Option<String>,
    pub bot_first_name: Option<String>,
    pub chats: Vec<TelegramDetectedChat>,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct SendTelegramTestRequest {
    pub chat_id: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TelegramTestResponse {
    pub ok: bool,
    pub sent_count: usize,
    pub bot_username: Option<String>,
    pub message: String,
}
