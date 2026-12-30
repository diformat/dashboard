use std::{str::FromStr, time::Duration};

use chrono::Utc;
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
    SqlitePool,
};
use uuid::Uuid;

use crate::{auth::hash_password_async, config::Config, error::AppError};

pub async fn init_db(config: &Config) -> Result<SqlitePool, AppError> {
    if let Some(path_str) = config
        .database_url
        .strip_prefix("sqlite://")
        .or_else(|| config.database_url.strip_prefix("sqlite:"))
    {
        let path_without_query = path_str.split('?').next().unwrap_or(path_str);
        if path_without_query != ":memory:" && !path_without_query.is_empty() {
            if let Some(parent) = std::path::Path::new(path_without_query).parent() {
                if !parent.as_os_str().is_empty() {
                    tokio::fs::create_dir_all(parent).await.map_err(|e| {
                        AppError::Internal(format!("Failed to create SQLite data directory: {e}"))
                    })?;
                }
            }
        }
    }

    let opts = SqliteConnectOptions::from_str(&config.database_url)
        .map_err(|e| AppError::Internal(format!("Invalid DATABASE_URL: {e}")))?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(15));

    let max_conns = if config.database_url.contains(":memory:")
        && !config.database_url.contains("cache=shared")
    {
        1
    } else {
        5
    };

    let pool = SqlitePoolOptions::new()
        .max_connections(max_conns)
        .connect_with(opts)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to connect to SQLite: {e}")))?;

    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .map_err(|e| AppError::Internal(format!("Database migration failed: {e}")))?;

    bootstrap_admin(&pool, config).await?;

    Ok(pool)
}

async fn bootstrap_admin(pool: &SqlitePool, config: &Config) -> Result<(), AppError> {
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM admin_users")
        .fetch_one(pool)
        .await?;

    if count > 0 {
        return Ok(());
    }

    let password = config.admin_password.as_deref().ok_or_else(|| {
        AppError::Internal(
            "No admin user exists yet and ADMIN_PASSWORD is not set in environment".to_string(),
        )
    })?;

    let id = Uuid::now_v7().to_string();
    let password_hash = hash_password_async(password.to_string()).await?;
    let now = Utc::now().to_rfc3339();

    sqlx::query(
        "INSERT INTO admin_users (id, username, password_hash, created_at, updated_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&config.admin_username)
    .bind(&password_hash)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    tracing::info!(username = %config.admin_username, "Bootstrapped initial admin user");
    Ok(())
}

pub async fn record_activity<'e, E>(
    executor: E,
    carousel_id: &str,
    actor_type: &str,
    actor_id: &str,
    actor_label: &str,
    action: &str,
    details: serde_json::Value,
) -> Result<(), AppError>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let id = Uuid::now_v7().to_string();
    let now = Utc::now().to_rfc3339();
    let details_str = serde_json::to_string(&details).unwrap_or_else(|_| "{}".to_string());

    sqlx::query(
        "INSERT INTO carousel_activities (id, carousel_id, actor_type, actor_id, actor_label, action, details, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(carousel_id)
    .bind(actor_type)
    .bind(actor_id)
    .bind(actor_label)
    .bind(action)
    .bind(details_str)
    .bind(now)
    .execute(executor)
    .await?;

    Ok(())
}

pub async fn record_order_activity<'e, E>(
    executor: E,
    order_id: &str,
    actor_type: &str,
    actor_id: &str,
    actor_label: &str,
    action: &str,
    details: serde_json::Value,
) -> Result<(), AppError>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let id = Uuid::now_v7().to_string();
    let now = Utc::now().to_rfc3339();
    let details_str = serde_json::to_string(&details).unwrap_or_else(|_| "{}".to_string());

    sqlx::query(
        "INSERT INTO order_activities (id, order_id, actor_type, actor_id, actor_label, action, details, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(order_id)
    .bind(actor_type)
    .bind(actor_id)
    .bind(actor_label)
    .bind(action)
    .bind(details_str)
    .bind(now)
    .execute(executor)
    .await?;

    Ok(())
}
