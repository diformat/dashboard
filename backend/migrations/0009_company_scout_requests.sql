CREATE TABLE IF NOT EXISTS company_scrape_requests (
    id TEXT PRIMARY KEY,
    order_id TEXT REFERENCES orders(id) ON DELETE SET NULL,
    order_code TEXT,
    company_name TEXT NOT NULL,
    company_url TEXT,
    location_hint TEXT,
    focus_fields_json TEXT NOT NULL DEFAULT '[]',
    request_notes TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'pending',
    priority TEXT NOT NULL DEFAULT 'normal',
    requested_by_type TEXT NOT NULL,
    requested_by_id TEXT NOT NULL,
    requested_by_label TEXT NOT NULL,
    locked_by TEXT,
    locked_until TEXT,
    result_profile_json TEXT,
    result_summary TEXT,
    sources_json TEXT NOT NULL DEFAULT '[]',
    raw_excerpt TEXT,
    scrape_method TEXT,
    llm_used INTEGER NOT NULL DEFAULT 0,
    last_error TEXT,
    applied_to_order_at TEXT,
    applied_by TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    completed_at TEXT
);

CREATE INDEX IF NOT EXISTS idx_scout_requests_status_created
    ON company_scrape_requests (status, created_at ASC);

CREATE INDEX IF NOT EXISTS idx_scout_requests_order_id
    ON company_scrape_requests (order_id, created_at DESC);
