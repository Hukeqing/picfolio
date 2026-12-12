ALTER TABLE intakes ADD COLUMN fetched_at INTEGER;
-- Older staged rows have no historical download timestamp; preserve an estimate.
UPDATE intakes SET fetched_at = updated_at WHERE status = 'staged';
CREATE INDEX idx_intakes_fetched_review ON intakes(owner_user_id, status, fetched_at, id)
    WHERE history_hidden_at IS NULL;
