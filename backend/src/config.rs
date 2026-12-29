use std::env;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageKind {
    Local,
    R2,
}

#[derive(Debug, Clone)]
pub struct R2Config {
    pub endpoint: String,
    pub bucket: String,
    pub access_key_id: String,
    pub secret_access_key: String,
    pub region: String,
}

#[derive(Debug, Clone)]
pub struct MetaInstagramConfig {
    pub app_id: Option<String>,
    pub app_secret: Option<String>,
    pub unified_login_config_id: Option<String>,
    pub oauth_redirect_uri: Option<String>,
    pub graph_version: String,
    pub graph_base_url: String,
    pub oauth_dialog_base_url: String,
    pub webhook_verify_token: Option<String>,
    pub frontend_base_url: Option<String>,
    pub token_encryption_key: Option<String>,
    pub configured_permissions: Vec<String>,
    pub allow_insecure_media_urls: bool,
    pub container_poll_interval_ms: u64,
    pub container_poll_max_attempts: usize,
}

impl Default for MetaInstagramConfig {
    fn default() -> Self {
        Self {
            app_id: None,
            app_secret: None,
            unified_login_config_id: None,
            oauth_redirect_uri: None,
            graph_version: "v27.0".to_string(),
            graph_base_url: "https://graph.facebook.com".to_string(),
            oauth_dialog_base_url: "https://www.facebook.com/dialog/oauth".to_string(),
            webhook_verify_token: None,
            frontend_base_url: None,
            token_encryption_key: None,
            configured_permissions: vec![
                "instagram_basic".to_string(),
                "instagram_content_publish".to_string(),
            ],
            allow_insecure_media_urls: false,
            container_poll_interval_ms: 2000,
            container_poll_max_attempts: 20,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MarketingScheduleConfig {
    pub enabled: bool,
    pub weekday: String,
    pub hour_utc: u32,
}

impl Default for MarketingScheduleConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            weekday: "monday".to_string(),
            hour_utc: 1, // 08:00 WIB
        }
    }
}

#[derive(Debug, Clone)]
pub struct RateLimitConfig {
    pub admin_login_max_attempts: usize,
    pub admin_login_window_secs: u64,
    pub customer_order_read_max_requests: usize,
    pub customer_order_read_window_secs: u64,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            admin_login_max_attempts: 10,
            admin_login_window_secs: 900,
            customer_order_read_max_requests: 30,
            customer_order_read_window_secs: 900,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TelegramConfig {
    pub enabled: bool,
    pub bot_token: Option<String>,
    pub chat_ids: Vec<String>,
    pub api_base_url: String,
    pub dashboard_base_url: Option<String>,
}

impl Default for TelegramConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            bot_token: None,
            chat_ids: Vec::new(),
            api_base_url: "https://api.telegram.org".to_string(),
            dashboard_base_url: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub database_url: String,
    pub jwt_secret: String,
    pub jwt_ttl_hours: i64,
    pub admin_username: String,
    pub admin_password: Option<String>,
    pub cors_allowed_origins: Vec<String>,
    pub storage_kind: StorageKind,
    pub local_storage_dir: String,
    pub public_media_base_url: String,
    pub r2: Option<R2Config>,
    pub max_slide_bytes: usize,
    pub max_slides_per_carousel: usize,
    pub max_body_bytes: usize,
    pub claim_lease_seconds: i64,
    pub llm_base_url: Option<String>,
    pub llm_api_key: Option<String>,
    pub llm_model: String,
    pub public_intake_rate_limit_per_hour: usize,
    pub rate_limits: RateLimitConfig,
    pub meta_instagram: MetaInstagramConfig,
    pub marketing_schedule: MarketingScheduleConfig,
    pub telegram: TelegramConfig,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let host = env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
        let port = env::var("PORT")
            .unwrap_or_else(|_| "8080".to_string())
            .parse::<u16>()
            .map_err(|e| format!("Invalid PORT: {e}"))?;

        let database_url =
            env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://./data/dashboard.db".to_string());

        let jwt_secret = env::var("JWT_SECRET").map_err(|_| {
            "JWT_SECRET is required (set a random string of at least 32 characters)".to_string()
        })?;
        if jwt_secret.len() < 32 {
            tracing::warn!(
                "JWT_SECRET is shorter than 32 characters; use a stronger secret in production"
            );
        }

        let jwt_ttl_hours = env::var("JWT_TTL_HOURS")
            .unwrap_or_else(|_| "168".to_string())
            .parse::<i64>()
            .map_err(|e| format!("Invalid JWT_TTL_HOURS: {e}"))?;

        let admin_username = env::var("ADMIN_USERNAME").unwrap_or_else(|_| "admin".to_string());
        let admin_password = env::var("ADMIN_PASSWORD")
            .ok()
            .filter(|v| !v.trim().is_empty());

        let cors_allowed_origins: Vec<String> = env::var("CORS_ALLOWED_ORIGINS")
            .unwrap_or_else(|_| {
                "https://dashboard.diformat.id,https://diformat.id,https://www.diformat.id,http://localhost:5173,http://127.0.0.1:5173".to_string()
            })
            .split(',')
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .collect();

        let storage_raw = env::var("STORAGE_BACKEND")
            .unwrap_or_else(|_| "local".to_string())
            .to_lowercase();
        let storage_kind = match storage_raw.as_str() {
            "local" => StorageKind::Local,
            "r2" => StorageKind::R2,
            other => {
                return Err(format!(
                    "Invalid STORAGE_BACKEND '{other}': expected 'local' or 'r2'"
                ));
            }
        };

        let local_storage_dir =
            env::var("LOCAL_STORAGE_DIR").unwrap_or_else(|_| "./data/uploads".to_string());

        let r2 = if storage_kind == StorageKind::R2 {
            let account_id = env::var("R2_ACCOUNT_ID").ok().filter(|v| !v.is_empty());
            let endpoint = env::var("R2_ENDPOINT")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .or_else(|| {
                    account_id
                        .as_ref()
                        .map(|id| format!("https://{id}.r2.cloudflarestorage.com"))
                })
                .ok_or_else(|| {
                    "R2_ACCOUNT_ID or R2_ENDPOINT is required when STORAGE_BACKEND=r2".to_string()
                })?
                .trim_end_matches('/')
                .to_string();

            let bucket = env::var("R2_BUCKET")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| "R2_BUCKET is required when STORAGE_BACKEND=r2".to_string())?;
            let access_key_id = env::var("R2_ACCESS_KEY_ID")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| {
                    "R2_ACCESS_KEY_ID is required when STORAGE_BACKEND=r2".to_string()
                })?;
            let secret_access_key = env::var("R2_SECRET_ACCESS_KEY")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| {
                    "R2_SECRET_ACCESS_KEY is required when STORAGE_BACKEND=r2".to_string()
                })?;
            let region = env::var("R2_REGION").unwrap_or_else(|_| "auto".to_string());

            Some(R2Config {
                endpoint,
                bucket,
                access_key_id,
                secret_access_key,
                region,
            })
        } else {
            None
        };

        let public_media_base_url = env::var("PUBLIC_MEDIA_BASE_URL")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(|v| v.trim_end_matches('/').to_string())
            .or_else(|| {
                if storage_kind == StorageKind::Local {
                    Some(format!("http://localhost:{port}/media"))
                } else {
                    None
                }
            })
            .ok_or_else(|| {
                "PUBLIC_MEDIA_BASE_URL is required when STORAGE_BACKEND=r2 (e.g. https://cdn.diformat.id)"
                    .to_string()
            })?;

        let max_slide_bytes = env::var("MAX_SLIDE_BYTES")
            .unwrap_or_else(|_| "10485760".to_string())
            .parse::<usize>()
            .map_err(|e| format!("Invalid MAX_SLIDE_BYTES: {e}"))?;

        let max_slides_per_carousel = env::var("MAX_SLIDES_PER_CAROUSEL")
            .unwrap_or_else(|_| "20".to_string())
            .parse::<usize>()
            .map_err(|e| format!("Invalid MAX_SLIDES_PER_CAROUSEL: {e}"))?;

        let max_body_bytes = env::var("MAX_BODY_BYTES")
            .unwrap_or_else(|_| "104857600".to_string())
            .parse::<usize>()
            .map_err(|e| format!("Invalid MAX_BODY_BYTES: {e}"))?;

        let claim_lease_seconds = env::var("CLAIM_LEASE_SECONDS")
            .unwrap_or_else(|_| "900".to_string())
            .parse::<i64>()
            .map_err(|e| format!("Invalid CLAIM_LEASE_SECONDS: {e}"))?;

        let llm_base_url = env::var("LLM_BASE_URL")
            .ok()
            .map(|v| v.trim().trim_end_matches('/').to_string())
            .filter(|v| !v.is_empty());

        let llm_api_key = env::var("LLM_API_KEY")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());

        let llm_model = env::var("LLM_MODEL")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "gpt-4o-mini".to_string());

        let public_intake_rate_limit_per_hour = env::var("PUBLIC_INTAKE_RATE_LIMIT_PER_HOUR")
            .unwrap_or_else(|_| "20".to_string())
            .parse::<usize>()
            .map_err(|e| format!("Invalid PUBLIC_INTAKE_RATE_LIMIT_PER_HOUR: {e}"))?;

        let opt_env = |name: &str| {
            env::var(name)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };

        let meta_defaults = MetaInstagramConfig::default();
        let meta_graph_version =
            opt_env("META_GRAPH_VERSION").unwrap_or(meta_defaults.graph_version);
        let meta_graph_base_url = opt_env("META_GRAPH_BASE_URL")
            .map(|v| v.trim_end_matches('/').to_string())
            .unwrap_or(meta_defaults.graph_base_url);
        let meta_oauth_dialog_base_url = opt_env("META_OAUTH_DIALOG_BASE_URL")
            .map(|v| v.trim_end_matches('/').to_string())
            .unwrap_or(meta_defaults.oauth_dialog_base_url);
        let meta_frontend_base_url = opt_env("FRONTEND_BASE_URL")
            .map(|v| v.trim_end_matches('/').to_string())
            .or_else(|| {
                cors_allowed_origins
                    .iter()
                    .find(|origin| origin.as_str() != "*")
                    .cloned()
            });
        let meta_configured_permissions = opt_env("META_CONFIGURED_PERMISSIONS")
            .map(|raw| {
                raw.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            })
            .filter(|list| !list.is_empty())
            .unwrap_or(meta_defaults.configured_permissions);
        let meta_allow_insecure_media_urls = env::var("META_ALLOW_INSECURE_MEDIA_URLS")
            .ok()
            .map(|v| {
                matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                )
            })
            .unwrap_or(false);
        let meta_container_poll_interval_ms = env::var("META_CONTAINER_POLL_INTERVAL_MS")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(|v| {
                v.trim()
                    .parse::<u64>()
                    .map_err(|e| format!("Invalid META_CONTAINER_POLL_INTERVAL_MS: {e}"))
            })
            .transpose()?
            .unwrap_or(meta_defaults.container_poll_interval_ms);
        let meta_container_poll_max_attempts = env::var("META_CONTAINER_POLL_MAX_ATTEMPTS")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(|v| {
                v.trim()
                    .parse::<usize>()
                    .map_err(|e| format!("Invalid META_CONTAINER_POLL_MAX_ATTEMPTS: {e}"))
            })
            .transpose()?
            .unwrap_or(meta_defaults.container_poll_max_attempts)
            .max(1);

        let meta_instagram = MetaInstagramConfig {
            app_id: opt_env("META_APP_ID"),
            app_secret: opt_env("META_APP_SECRET"),
            unified_login_config_id: opt_env("META_UNIFIED_LOGIN_CONFIG_ID"),
            oauth_redirect_uri: opt_env("META_OAUTH_REDIRECT_URI"),
            graph_version: meta_graph_version,
            graph_base_url: meta_graph_base_url,
            oauth_dialog_base_url: meta_oauth_dialog_base_url,
            webhook_verify_token: opt_env("META_WEBHOOK_VERIFY_TOKEN"),
            frontend_base_url: meta_frontend_base_url,
            token_encryption_key: opt_env("META_TOKEN_ENCRYPTION_KEY"),
            configured_permissions: meta_configured_permissions,
            allow_insecure_media_urls: meta_allow_insecure_media_urls,
            container_poll_interval_ms: meta_container_poll_interval_ms,
            container_poll_max_attempts: meta_container_poll_max_attempts,
        };

        let marketing_defaults = MarketingScheduleConfig::default();
        let marketing_enabled = env::var("MARKETING_AUTO_WEEKLY_ENABLED")
            .ok()
            .map(|v| {
                !matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "0" | "false" | "no" | "off"
                )
            })
            .unwrap_or(marketing_defaults.enabled);
        let marketing_weekday = opt_env("MARKETING_WEEKLY_DAY")
            .map(|v| v.to_ascii_lowercase())
            .unwrap_or(marketing_defaults.weekday);
        let marketing_hour_utc = env::var("MARKETING_WEEKLY_HOUR_UTC")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(|v| {
                v.trim()
                    .parse::<u32>()
                    .map_err(|e| format!("Invalid MARKETING_WEEKLY_HOUR_UTC: {e}"))
            })
            .transpose()?
            .unwrap_or(marketing_defaults.hour_utc)
            .min(23);
        let marketing_schedule = MarketingScheduleConfig {
            enabled: marketing_enabled,
            weekday: marketing_weekday,
            hour_utc: marketing_hour_utc,
        };

        let rl_defaults = RateLimitConfig::default();
        let parse_usize_env = |name: &str, default: usize| -> Result<usize, String> {
            env::var(name)
                .ok()
                .filter(|v| !v.trim().is_empty())
                .map(|v| {
                    v.trim()
                        .parse::<usize>()
                        .map_err(|e| format!("Invalid {name}: {e}"))
                })
                .transpose()
                .map(|v| v.unwrap_or(default))
        };
        let parse_u64_env = |name: &str, default: u64| -> Result<u64, String> {
            env::var(name)
                .ok()
                .filter(|v| !v.trim().is_empty())
                .map(|v| {
                    v.trim()
                        .parse::<u64>()
                        .map_err(|e| format!("Invalid {name}: {e}"))
                })
                .transpose()
                .map(|v| v.unwrap_or(default))
        };
        let rate_limits = RateLimitConfig {
            admin_login_max_attempts: parse_usize_env(
                "ADMIN_LOGIN_RATE_LIMIT_MAX",
                rl_defaults.admin_login_max_attempts,
            )?,
            admin_login_window_secs: parse_u64_env(
                "ADMIN_LOGIN_RATE_LIMIT_WINDOW_SECS",
                rl_defaults.admin_login_window_secs,
            )?,
            customer_order_read_max_requests: parse_usize_env(
                "PUBLIC_ORDER_READ_RATE_LIMIT_MAX",
                rl_defaults.customer_order_read_max_requests,
            )?,
            customer_order_read_window_secs: parse_u64_env(
                "PUBLIC_ORDER_READ_RATE_LIMIT_WINDOW_SECS",
                rl_defaults.customer_order_read_window_secs,
            )?,
        };

        let tg_defaults = TelegramConfig::default();
        let telegram_enabled = env::var("TELEGRAM_NOTIFICATIONS_ENABLED")
            .ok()
            .map(|v| {
                !matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "0" | "false" | "no" | "off"
                )
            })
            .unwrap_or(tg_defaults.enabled);
        let telegram_bot_token = opt_env("TELEGRAM_BOT_TOKEN");
        let telegram_chat_ids = opt_env("TELEGRAM_CHAT_ID")
            .map(|raw| {
                raw.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let telegram_api_base_url = opt_env("TELEGRAM_API_BASE_URL")
            .map(|v| v.trim_end_matches('/').to_string())
            .unwrap_or(tg_defaults.api_base_url);
        let telegram_dashboard_base_url = meta_instagram.frontend_base_url.clone();
        let telegram = TelegramConfig {
            enabled: telegram_enabled,
            bot_token: telegram_bot_token,
            chat_ids: telegram_chat_ids,
            api_base_url: telegram_api_base_url,
            dashboard_base_url: telegram_dashboard_base_url,
        };

        Ok(Self {
            host,
            port,
            database_url,
            jwt_secret,
            jwt_ttl_hours,
            admin_username,
            admin_password,
            cors_allowed_origins,
            storage_kind,
            local_storage_dir,
            public_media_base_url,
            r2,
            max_slide_bytes,
            max_slides_per_carousel,
            max_body_bytes,
            claim_lease_seconds,
            llm_base_url,
            llm_api_key,
            llm_model,
            public_intake_rate_limit_per_hour,
            rate_limits,
            meta_instagram,
            marketing_schedule,
            telegram,
        })
    }
}
