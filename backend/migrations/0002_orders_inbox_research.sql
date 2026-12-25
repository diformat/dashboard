CREATE TABLE IF NOT EXISTS orders (
    id TEXT PRIMARY KEY,
    order_code TEXT NOT NULL UNIQUE,
    client_name TEXT NOT NULL,
    client_wa TEXT NOT NULL,
    report_type TEXT NOT NULL,
    package_type TEXT NOT NULL,
    deadline_at TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'intake_pending',
    raw_notes TEXT NOT NULL DEFAULT '',
    guideline_text TEXT NOT NULL DEFAULT '',
    raw_docx_extracted_text TEXT NOT NULL DEFAULT '',
    extracted_guideline_json TEXT,
    quote_estimate_json TEXT,
    wa_reply_draft TEXT,
    outline_json TEXT,
    draft_sections_json TEXT,
    generated_docx_key TEXT,
    generated_docx_filename TEXT,
    generated_docx_size_bytes INTEGER,
    qa_report_json TEXT,
    flywheel_idea_id TEXT,
    created_by TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    completed_at TEXT
);

CREATE INDEX IF NOT EXISTS idx_orders_status_deadline
    ON orders (status, deadline_at ASC);

CREATE INDEX IF NOT EXISTS idx_orders_created_at
    ON orders (created_at DESC);

CREATE INDEX IF NOT EXISTS idx_orders_order_code
    ON orders (order_code);

CREATE TABLE IF NOT EXISTS order_files (
    id TEXT PRIMARY KEY,
    order_id TEXT NOT NULL REFERENCES orders(id) ON DELETE CASCADE,
    file_kind TEXT NOT NULL,
    storage_key TEXT NOT NULL UNIQUE,
    filename TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_order_files_order_kind
    ON order_files (order_id, file_kind);

CREATE TABLE IF NOT EXISTS order_activities (
    id TEXT PRIMARY KEY,
    order_id TEXT NOT NULL REFERENCES orders(id) ON DELETE CASCADE,
    actor_type TEXT NOT NULL,
    actor_id TEXT NOT NULL,
    actor_label TEXT NOT NULL,
    action TEXT NOT NULL,
    details TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_order_activities_order_created
    ON order_activities (order_id, created_at DESC);

CREATE TABLE IF NOT EXISTS research_ideas (
    id TEXT PRIMARY KEY,
    source_type TEXT NOT NULL DEFAULT 'manual',
    source_order_id TEXT,
    idea_type TEXT NOT NULL,
    title TEXT NOT NULL,
    hook TEXT NOT NULL DEFAULT '',
    angle TEXT NOT NULL DEFAULT '',
    outline_points TEXT NOT NULL DEFAULT '[]',
    target_category TEXT,
    tags TEXT NOT NULL DEFAULT '[]',
    status TEXT NOT NULL DEFAULT 'pending',
    promoted_carousel_id TEXT,
    anonymization_report TEXT,
    created_by TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_research_ideas_status_created
    ON research_ideas (status, created_at DESC);

CREATE TABLE IF NOT EXISTS permission_requests (
    id TEXT PRIMARY KEY,
    gate_type TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    title TEXT NOT NULL,
    summary TEXT NOT NULL,
    payload_json TEXT NOT NULL DEFAULT '{}',
    status TEXT NOT NULL DEFAULT 'pending',
    decision_note TEXT,
    decided_by TEXT,
    decided_at TEXT,
    created_by TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_permission_requests_status_created
    ON permission_requests (status, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_permission_requests_entity_gate
    ON permission_requests (entity_type, entity_id, gate_type);
