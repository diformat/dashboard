CREATE TABLE IF NOT EXISTS marketing_weekly_reports (
    id TEXT PRIMARY KEY,
    week_label TEXT NOT NULL,
    period_start TEXT NOT NULL,
    period_end TEXT NOT NULL,
    channel TEXT NOT NULL DEFAULT 'all',
    title TEXT NOT NULL,
    executive_summary TEXT NOT NULL,
    short_note TEXT NOT NULL,
    metrics_json TEXT NOT NULL,
    analysis_points_json TEXT NOT NULL DEFAULT '[]',
    action_items_json TEXT NOT NULL DEFAULT '[]',
    top_content_json TEXT NOT NULL DEFAULT '[]',
    data_source TEXT NOT NULL DEFAULT 'internal_telemetry',
    llm_used INTEGER NOT NULL DEFAULT 0,
    llm_model TEXT,
    custom_focus TEXT,
    status TEXT NOT NULL DEFAULT 'submitted',
    executive_note TEXT,
    acknowledged_by TEXT,
    acknowledged_at TEXT,
    created_by TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_marketing_reports_period
    ON marketing_weekly_reports (period_end DESC, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_marketing_reports_week_channel
    ON marketing_weekly_reports (week_label, channel);
