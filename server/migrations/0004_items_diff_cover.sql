ALTER TABLE items ADD COLUMN diff_cover_id INTEGER;
CREATE INDEX IF NOT EXISTS idx_items_diff_cover_id ON items(diff_cover_id);
