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

        let cors_allowed_origins = env::var("CORS_ALLOWED_ORIGINS")
            .unwrap_or_else(|_| "http://localhost:5173,http://127.0.0.1:5173".to_string())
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
        })
    }
}
