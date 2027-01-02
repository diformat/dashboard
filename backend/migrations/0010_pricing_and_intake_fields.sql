ALTER TABLE orders ADD COLUMN major TEXT NOT NULL DEFAULT '';
ALTER TABLE orders ADD COLUMN institution_name TEXT NOT NULL DEFAULT '';

CREATE TABLE IF NOT EXISTS order_pricing_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    paket_rapi_base_idr INTEGER NOT NULL DEFAULT 45000,
    paket_lengkap_base_idr INTEGER NOT NULL DEFAULT 120000,
    base_pages_included INTEGER NOT NULL DEFAULT 20,
    extra_page_step INTEGER NOT NULL DEFAULT 10,
    extra_page_fee_idr INTEGER NOT NULL DEFAULT 15000,
    base_chapters_included INTEGER NOT NULL DEFAULT 5,
    extra_chapter_fee_idr INTEGER NOT NULL DEFAULT 10000,
    express_max_hours INTEGER NOT NULL DEFAULT 24,
    express_multiplier REAL NOT NULL DEFAULT 0.50,
    priority_max_hours INTEGER NOT NULL DEFAULT 72,
    priority_multiplier REAL NOT NULL DEFAULT 0.25,
    rounding_unit_idr INTEGER NOT NULL DEFAULT 1000,
    updated_by TEXT,
    updated_at TEXT NOT NULL
);
