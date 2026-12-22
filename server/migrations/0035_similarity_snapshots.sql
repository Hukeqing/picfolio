-- The current snapshot generator cannot decode AVIF or HEIC.
DROP VIEW similarity_items;
CREATE VIEW similarity_items AS
SELECT id, hash, width, height, file_type, file_size, file_path FROM items
WHERE deleted_at IS NULL AND diff_cover_id IS NULL AND file_type IN (1,2,3,7);
UPDATE config SET value=value+1 WHERE key='similarity_revision';
