ALTER TABLE items ADD COLUMN added_at INTEGER;
UPDATE items SET added_at = CASE WHEN typeof(created_at) IN ('integer', 'real') THEN CAST(created_at AS INTEGER) ELSE unixepoch(created_at) END;
CREATE INDEX idx_items_added_at ON items(added_at);
CREATE TRIGGER items_set_added_at AFTER INSERT ON items
WHEN NEW.added_at IS NULL
BEGIN
  UPDATE items SET added_at = unixepoch() WHERE id = NEW.id;
END;
