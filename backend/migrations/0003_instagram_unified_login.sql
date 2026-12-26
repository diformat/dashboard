CREATE TABLE IF NOT EXISTS instagram_oauth_states (
    state TEXT PRIMARY KEY,
    admin_user_id TEXT NOT NULL,
    return_url TEXT NOT NULL,
    rerequest INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_instagram_oauth_states_expires
    ON instagram_oauth_states (expires_at);

CREATE TABLE IF NOT EXISTS instagram_connections (
    id TEXT PRIMARY KEY,
    ig_account_id TEXT NOT NULL UNIQUE,
    username TEXT,
    name TEXT,
    profile_picture_url TEXT,
    followers_count INTEGER,
    media_count INTEGER,
    login_mode TEXT NOT NULL DEFAULT 'unified_login',
    token_type TEXT NOT NULL DEFAULT 'system_user',
    access_token_enc TEXT NOT NULL,
    token_expires_at TEXT,
    client_business_id TEXT,
    system_user_id TEXT,
    config_id TEXT,
    granted_scopes TEXT NOT NULL DEFAULT '[]',
    permissions_source TEXT NOT NULL DEFAULT 'configuration',
    status TEXT NOT NULL DEFAULT 'active',
    is_active INTEGER NOT NULL DEFAULT 0,
    webhook_subscribed INTEGER NOT NULL DEFAULT 0,
    webhook_fields TEXT NOT NULL DEFAULT '[]',
    webhook_checked_at TEXT,
    last_error TEXT,
    last_verified_at TEXT,
    connected_by TEXT NOT NULL,
    connected_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_instagram_connections_active_updated
    ON instagram_connections (is_active, updated_at DESC);

CREATE INDEX IF NOT EXISTS idx_instagram_connections_system_user
    ON instagram_connections (system_user_id);

CREATE TABLE IF NOT EXISTS instagram_webhook_events (
    id TEXT PRIMARY KEY,
    object_type TEXT NOT NULL,
    ig_account_id TEXT,
    field TEXT,
    summary TEXT NOT NULL,
    received_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_instagram_webhook_events_received
    ON instagram_webhook_events (received_at DESC);

CREATE TABLE IF NOT EXISTS meta_data_deletion_requests (
    confirmation_code TEXT PRIMARY KEY,
    meta_user_id_hash TEXT NOT NULL,
    affected_connections INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'completed',
    requested_at TEXT NOT NULL,
    completed_at TEXT NOT NULL
);
