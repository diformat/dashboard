use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{http::HeaderMap, Router};
use sqlx::SqlitePool;

use crate::{config::Config, storage::StorageClient};

pub mod agents;
pub mod auth;
pub mod config;
pub mod db;
pub mod docx_engine;
pub mod error;
pub mod instagram;
pub mod llm;
pub mod marketing;
pub mod media;
pub mod models;
pub mod routes;
pub mod scout;
pub mod storage;
pub mod telegram;

pub fn client_ip_from_headers(headers: &HeaderMap) -> String {
    headers
        .get("cf-connecting-ip")
        .or_else(|| headers.get("x-forwarded-for"))
        .or_else(|| headers.get("x-real-ip"))
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("unknown")
        .to_string()
}

#[derive(Clone, Default)]
pub struct IntakeRateLimiter {
    hits: Arc<Mutex<HashMap<String, Vec<Instant>>>>,
}

impl IntakeRateLimiter {
    /// Checks and records a hit for `(bucket, key)` within a rolling `window_secs` window.
    /// Returns `Err(retry_after_secs)` when the limit has been reached.
    pub fn check_window(
        &self,
        bucket: &str,
        key: &str,
        max_hits: usize,
        window_secs: u64,
    ) -> Result<(), u64> {
        if max_hits == 0 || window_secs == 0 {
            return Ok(());
        }
        let now = Instant::now();
        let window = Duration::from_secs(window_secs);
        let composite_key = format!("{bucket}:{key}");
        let mut map = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() > 256 {
            map.retain(|_, ts_list| {
                ts_list.retain(|ts| now.duration_since(*ts) < window);
                !ts_list.is_empty()
            });
        }
        let entry = map.entry(composite_key).or_default();
        entry.retain(|ts| now.duration_since(*ts) < window);
        if entry.len() >= max_hits {
            let oldest = entry.first().copied().unwrap_or(now);
            let elapsed = now.duration_since(oldest);
            let remaining = window.saturating_sub(elapsed).as_secs();
            return Err(remaining.max(1));
        }
        entry.push(now);
        Ok(())
    }

    pub fn check_and_record(&self, key: &str, max_per_hour: usize) -> bool {
        self.check_window("intake", key, max_per_hour, 3600).is_ok()
    }
}

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub storage: StorageClient,
    pub config: Arc<Config>,
    pub intake_rate_limiter: IntakeRateLimiter,
}

pub fn build_app(state: AppState) -> Router {
    routes::build_router(state)
}
