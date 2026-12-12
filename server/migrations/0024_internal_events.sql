CREATE TABLE IF NOT EXISTS internal_events (
    id TEXT PRIMARY KEY,
    operation_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    schema_version INTEGER NOT NULL DEFAULT 1,
    actor_id INTEGER NOT NULL,
    payload_json TEXT NOT NULL CHECK(length(CAST(payload_json AS BLOB)) <= 65536),
    occurred_at INTEGER NOT NULL,
    trigger_at INTEGER NOT NULL,
    next_attempt_at INTEGER,
    status TEXT NOT NULL CHECK(status IN ('pending','processing','retrying','succeeded','skipped','failed')),
    retry_count INTEGER NOT NULL DEFAULT 0,
    max_retries INTEGER NOT NULL CHECK(max_retries BETWEEN 0 AND 10),
    consumers_json TEXT NOT NULL CHECK(length(CAST(consumers_json AS BLOB)) <= 32768),
    lease_id TEXT,
    last_error_code TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    finished_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_internal_events_due ON internal_events(next_attempt_at, id)
    WHERE status IN ('pending','retrying');
CREATE INDEX IF NOT EXISTS idx_internal_events_processing ON internal_events(lease_id)
    WHERE status = 'processing';
CREATE INDEX IF NOT EXISTS idx_internal_events_finished ON internal_events(finished_at, id)
    WHERE status IN ('succeeded','skipped','failed');
CREATE INDEX IF NOT EXISTS idx_internal_events_operation ON internal_events(operation_id);
CREATE UNIQUE INDEX IF NOT EXISTS idx_jobs_dispatch_events ON jobs(kind) WHERE kind = 'dispatch_events';
