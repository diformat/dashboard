CREATE TABLE IF NOT EXISTS telegram_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    enabled INTEGER NOT NULL DEFAULT 1,
    bot_token_enc TEXT,
    bot_username TEXT,
    chat_ids TEXT NOT NULL DEFAULT '',
    notify_gates_json TEXT NOT NULL DEFAULT '["order_quote","order_outline","order_qa","carousel_publish","research_idea","marketing_weekly_report"]',
    notify_workplace_notes INTEGER NOT NULL DEFAULT 1,
    notify_instagram_publish INTEGER NOT NULL DEFAULT 1,
    dashboard_base_url TEXT,
    last_sent_at TEXT,
    last_error TEXT,
    updated_by TEXT,
    updated_at TEXT NOT NULL
);
