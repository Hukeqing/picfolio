CREATE TABLE intakes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    owner_user_id INTEGER NOT NULL,
    source_kind TEXT NOT NULL,
    provider TEXT,
    trigger_type TEXT NOT NULL,
    destination TEXT NOT NULL,
    source_url TEXT NOT NULL,
    original_url TEXT NOT NULL,
    staging_path TEXT,
    filename TEXT,
    mime_type TEXT,
    width INTEGER,
    height INTEGER,
    content_hash TEXT,
    item_id INTEGER,
    status TEXT NOT NULL,
    attempt_count INTEGER NOT NULL DEFAULT 0,
    max_attempts INTEGER NOT NULL DEFAULT 3,
    next_retry_at INTEGER,
    metadata TEXT NOT NULL DEFAULT '{}',
    error TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    FOREIGN KEY (item_id) REFERENCES items(id)
);

CREATE INDEX idx_intakes_status_id ON intakes(status, id);
CREATE INDEX idx_intakes_owner_user_id_id ON intakes(owner_user_id, id DESC);
