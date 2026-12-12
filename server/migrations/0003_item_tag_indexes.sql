CREATE INDEX IF NOT EXISTS idx_item_tags_tag_id_item_id
    ON item_tags(tag_id, item_id);

CREATE UNIQUE INDEX IF NOT EXISTS ux_item_tags_item_id_tag_id
    ON item_tags(item_id, tag_id);
