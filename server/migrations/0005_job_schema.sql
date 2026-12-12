ALTER TABLE config ADD COLUMN default_value TEXT NOT NULL DEFAULT '';

CREATE TABLE IF NOT EXISTS jobs (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    status TEXT NOT NULL,
    trigger_type TEXT NOT NULL,
    payload TEXT NOT NULL DEFAULT '{}',
    priority INTEGER NOT NULL DEFAULT 0,
    progress_current INTEGER,
    progress_total INTEGER,
    progress_message TEXT,
    checkpoint TEXT NOT NULL DEFAULT '{}',
    result TEXT,
    error TEXT,
    retry_count INTEGER NOT NULL DEFAULT 0,
    max_retries INTEGER NOT NULL DEFAULT 0,
    scheduled_at INTEGER,
    started_at INTEGER,
    finished_at INTEGER,
    worker_id TEXT,
    heartbeat_at INTEGER,
    parent_job_id TEXT,
    created_by INTEGER,
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_jobs_status_scheduled_at
    ON jobs(status, scheduled_at, priority DESC, created_at);
CREATE INDEX IF NOT EXISTS idx_jobs_kind_created_at
    ON jobs(kind, created_at DESC);
