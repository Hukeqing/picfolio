ALTER TABLE jobs ADD COLUMN paused INTEGER NOT NULL DEFAULT 0 CHECK (paused IN (0, 1));
CREATE INDEX IF NOT EXISTS idx_jobs_paused_status_scheduled_at
    ON jobs(paused, status, scheduled_at, priority DESC, created_at);
