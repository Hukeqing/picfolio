-- These rows are durable deduplication markers, not actionable import work.
-- Keep them for future artist scans but remove them from task history.
UPDATE intakes
SET history_hidden_at = COALESCE(history_hidden_at, updated_at)
WHERE status = 'before_start';

-- The old date-based scanner may already have queued every historical work.
-- Stop only unparsed Pixiv candidates until the owner sets a new count.
-- Staged, reviewed and imported content remains untouched.
UPDATE intakes
SET status = 'legacy_backfill_paused',
    history_hidden_at = COALESCE(history_hidden_at, updated_at),
    state_version = state_version + 1
WHERE origin_job_id = 'periodic-pixiv-scan-0'
  AND media_count IS NULL
  AND review_decision IS NULL
  AND status IN ('queued', 'retrying', 'resolving');
