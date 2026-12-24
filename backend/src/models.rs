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
}

impl ApiScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            ApiScope::CarouselsRead => "carousels:read",
            ApiScope::CarouselsWrite => "carousels:write",
            ApiScope::CarouselsPublish => "carousels:publish",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "carousels:read" => Some(ApiScope::CarouselsRead),
            "carousels:write" => Some(ApiScope::CarouselsWrite),
            "carousels:publish" => Some(ApiScope::CarouselsPublish),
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
