CREATE TABLE IF NOT EXISTS admin_users (
    id TEXT PRIMARY KEY,
    username TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS api_keys (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    key_prefix TEXT NOT NULL,
    key_hash TEXT NOT NULL UNIQUE,
    scopes TEXT NOT NULL,
    created_at TEXT NOT NULL,
    last_used_at TEXT,
    expires_at TEXT,
    revoked_at TEXT
);

CREATE TABLE IF NOT EXISTS carousels (
    id TEXT PRIMARY KEY,
    external_id TEXT UNIQUE,
    title TEXT NOT NULL,
    caption TEXT NOT NULL DEFAULT '',
    hashtags TEXT NOT NULL DEFAULT '[]',
    category TEXT,
    tags TEXT NOT NULL DEFAULT '[]',
    notes TEXT NOT NULL DEFAULT '',
    aspect_ratio TEXT NOT NULL DEFAULT '4:5',
    status TEXT NOT NULL DEFAULT 'draft',
    scheduled_at TEXT,
    locked_by TEXT,
    locked_until TEXT,
    ig_post_id TEXT,
    ig_permalink TEXT,
    last_error TEXT,
    created_by TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    published_at TEXT
);

CREATE INDEX IF NOT EXISTS idx_carousels_status_scheduled
    ON carousels (status, scheduled_at);

CREATE INDEX IF NOT EXISTS idx_carousels_updated_at
    ON carousels (updated_at DESC);

CREATE INDEX IF NOT EXISTS idx_carousels_external_id
    ON carousels (external_id);

CREATE TABLE IF NOT EXISTS carousel_slides (
    id TEXT PRIMARY KEY,
    carousel_id TEXT NOT NULL REFERENCES carousels(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    storage_key TEXT NOT NULL UNIQUE,
    filename TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    width INTEGER NOT NULL,
    height INTEGER NOT NULL,
    alt_text TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_carousel_slides_carousel_position
    ON carousel_slides (carousel_id, position ASC);

CREATE TABLE IF NOT EXISTS carousel_activities (
    id TEXT PRIMARY KEY,
    carousel_id TEXT NOT NULL REFERENCES carousels(id) ON DELETE CASCADE,
    actor_type TEXT NOT NULL,
    actor_id TEXT NOT NULL,
    actor_label TEXT NOT NULL,
    action TEXT NOT NULL,
    details TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_carousel_activities_carousel_created
    ON carousel_activities (carousel_id, created_at DESC);
