use std::sync::Arc;

use axum::Router;
use sqlx::SqlitePool;

use crate::{config::Config, storage::StorageClient};

pub mod auth;
pub mod config;
pub mod db;
pub mod error;
pub mod media;
pub mod models;
pub mod routes;
pub mod storage;

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub storage: StorageClient,
    pub config: Arc<Config>,
}

pub fn build_app(state: AppState) -> Router {
    routes::build_router(state)
}
