CREATE TABLE IF NOT EXISTS instagram_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    app_id TEXT,
    app_secret_enc TEXT,
    unified_login_config_id TEXT,
    oauth_redirect_uri TEXT,
    webhook_verify_token TEXT,
    frontend_base_url TEXT,
    updated_by TEXT,
    updated_at TEXT NOT NULL
);
