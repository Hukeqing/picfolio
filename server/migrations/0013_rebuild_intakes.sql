-- The pre-1.3 intake queue represented one media file per row. Its contents
-- are intentionally retired; imported items and their files are untouched.
DROP TABLE intakes;

CREATE TABLE intakes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    owner_user_id INTEGER NOT NULL REFERENCES users(id),
    provider TEXT NOT NULL,
    source_key TEXT NOT NULL,
    source_url TEXT NOT NULL,
    origin_job_id TEXT REFERENCES jobs(id) ON DELETE SET NULL,
    origin_key TEXT,
    source_published_at INTEGER,
    source_not_before_at INTEGER,
    metadata_json TEXT NOT NULL DEFAULT '{}'
        CHECK (json_valid(metadata_json) AND json_type(metadata_json) = 'object'),
    media_count INTEGER CHECK (media_count IS NULL OR media_count > 0),
    media_json TEXT NOT NULL DEFAULT '[]'
        CHECK (json_valid(media_json) AND json_type(media_json) = 'array'),
    review_decision TEXT CHECK (review_decision IN ('approved', 'rejected')),
    import_options_json TEXT NOT NULL DEFAULT '{}'
        CHECK (json_valid(import_options_json) AND json_type(import_options_json) = 'object'),
    reviewed_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
    reviewed_at INTEGER,
    status TEXT NOT NULL,
    attempt_count INTEGER NOT NULL DEFAULT 0,
    next_retry_at INTEGER,
    error TEXT,
    history_hidden_at INTEGER,
    state_version INTEGER NOT NULL DEFAULT 0 CHECK (state_version >= 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE (owner_user_id, provider, source_key)
);

CREATE INDEX idx_intakes_claim_due ON intakes(status, next_retry_at, id);
CREATE INDEX idx_intakes_owner_status ON intakes(owner_user_id, status, id DESC);
CREATE INDEX idx_intakes_origin ON intakes(origin_job_id, origin_key, id DESC);
CREATE INDEX idx_intakes_review_queue ON intakes(id DESC)
    WHERE status = 'staged' AND review_decision IS NULL AND history_hidden_at IS NULL;
