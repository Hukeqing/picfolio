-- Both covers and members are already curated. Keep previous decisions for later ungrouping.
CREATE VIEW similarity_items AS
SELECT id, hash, width, height, file_type, file_size FROM items
WHERE deleted_at IS NULL AND diff_cover_id IS NULL AND file_type IN (1,2,3,5,6,7);

-- Recompare with items added while this image was in a group.
CREATE TRIGGER similarity_ungroup AFTER UPDATE OF diff_cover_id ON items
WHEN OLD.diff_cover_id IS NOT NULL AND NEW.diff_cover_id IS NULL
BEGIN
    DELETE FROM item_fingerprints WHERE item_id=NEW.id;
END;
