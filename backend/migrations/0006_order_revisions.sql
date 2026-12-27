CREATE TABLE IF NOT EXISTS order_revisions (
    id TEXT PRIMARY KEY,
    order_id TEXT NOT NULL REFERENCES orders(id) ON DELETE CASCADE,
    revision_number INTEGER NOT NULL,
    trigger_event TEXT NOT NULL,
    status_at_snapshot TEXT NOT NULL,
    note TEXT,
    raw_notes_snapshot TEXT NOT NULL DEFAULT '',
    guideline_text_snapshot TEXT NOT NULL DEFAULT '',
    raw_docx_extracted_text_snapshot TEXT NOT NULL DEFAULT '',
    client_files_json TEXT NOT NULL DEFAULT '[]',
    draft_sections_json TEXT,
    generated_docx_key TEXT,
    generated_docx_filename TEXT,
    generated_docx_size_bytes INTEGER,
    qa_report_json TEXT,
    qa_preview_files_json TEXT NOT NULL DEFAULT '[]',
    created_by TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(order_id, revision_number)
);

CREATE INDEX IF NOT EXISTS idx_order_revisions_order_num
    ON order_revisions (order_id, revision_number DESC);
