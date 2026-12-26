use std::{net::SocketAddr, sync::Arc};

use diformat_dashboard::{
    build_app,
    config::{Config, StorageKind},
    db::init_db,
    storage::{LocalStorage, R2Storage, StorageClient},
    AppState,
};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() {
    let _ = dotenvy::dotenv();

    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "diformat_dashboard=info,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let config = match Config::from_env() {
        Ok(cfg) => Arc::new(cfg),
        Err(err) => {
            tracing::error!("Configuration error: {err}");
            std::process::exit(1);
        }
    };

    let pool = match init_db(&config).await {
        Ok(p) => p,
        Err(err) => {
            tracing::error!("Database initialization failed: {err}");
            std::process::exit(1);
        }
    };

    let storage = match config.storage_kind {
        StorageKind::Local => {
            match LocalStorage::new(
                &config.local_storage_dir,
                config.public_media_base_url.clone(),
            )
            .await
            {
                Ok(s) => StorageClient::Local(s),
                Err(err) => {
                    tracing::error!("Local storage initialization failed: {err}");
                    std::process::exit(1);
                }
            }
        }
        StorageKind::R2 => {
            let r2_cfg = config.r2.clone().expect("r2 config validated");
            match R2Storage::new(r2_cfg, config.public_media_base_url.clone()) {
                Ok(s) => StorageClient::R2(s),
                Err(err) => {
                    tracing::error!("R2 storage initialization failed: {err}");
                    std::process::exit(1);
                }
            }
        }
    };

    let addr: SocketAddr = format!("{}:{}", config.host, config.port)
        .parse()
        .expect("valid HOST:PORT bind address");

    tracing::info!(
        %addr,
        storage = storage.kind_name(),
        media_base = %config.public_media_base_url,
        "Starting diformat.id dashboard API server"
    );

    let state = AppState {
        pool,
        storage,
        config,
        intake_rate_limiter: Default::default(),
    };
    diformat_dashboard::marketing::spawn_weekly_marketing_scheduler(state.clone());

    let app = build_app(state);

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind TCP listener");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("server error");
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    tracing::info!("Shutdown signal received, stopping server gracefully");
}
