CREATE TABLE IF NOT EXISTS workplace_notes (
    id TEXT PRIMARY KEY,
    content TEXT NOT NULL,
    author_role TEXT NOT NULL DEFAULT 'executive',
    author_label TEXT NOT NULL,
    color TEXT NOT NULL DEFAULT 'yellow',
    pinned INTEGER NOT NULL DEFAULT 1,
    created_by_type TEXT NOT NULL,
    created_by_id TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_workplace_notes_pinned_created
    ON workplace_notes (pinned DESC, created_at DESC);
