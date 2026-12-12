ALTER TABLE items ADD COLUMN deleted_at INTEGER;
ALTER TABLE items ADD COLUMN deleted_by INTEGER;

CREATE INDEX idx_items_deleted_at_id ON items(deleted_at, id);
