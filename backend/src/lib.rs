use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::Router;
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
pub mod storage;

#[derive(Clone, Default)]
pub struct IntakeRateLimiter {
    hits: Arc<Mutex<HashMap<String, Vec<Instant>>>>,
}

impl IntakeRateLimiter {
    pub fn check_and_record(&self, key: &str, max_per_hour: usize) -> bool {
        if max_per_hour == 0 {
            return true;
        }
        let now = Instant::now();
        let window = Duration::from_secs(3600);
        let mut map = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        let entry = map.entry(key.to_string()).or_default();
        entry.retain(|ts| now.duration_since(*ts) < window);
        if entry.len() >= max_per_hour {
            return false;
        }
        entry.push(now);
        true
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
