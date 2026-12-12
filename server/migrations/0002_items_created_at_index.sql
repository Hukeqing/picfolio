CREATE INDEX IF NOT EXISTS idx_items_created_at_id
    ON items(created_at DESC, id DESC);
