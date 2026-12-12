ALTER TABLE items ADD COLUMN diff_position INTEGER CHECK (diff_position >= 0);
CREATE INDEX idx_items_diff_position ON items(diff_cover_id, diff_position, id)
    WHERE deleted_at IS NULL AND diff_cover_id IS NOT NULL;

-- A single imported group must account for exactly the current set of members.
CREATE TEMP TABLE intake_pages AS
SELECT i.id AS intake_id, json_extract(m.value, '$.item_id') AS item_id,
       MIN(json_extract(m.value, '$.media_index')) AS page
FROM intakes i, json_each(CASE WHEN json_valid(i.media_json) THEN i.media_json ELSE '[]' END) m
WHERE i.status = 'imported' AND json_valid(i.import_options_json)
  AND json_extract(i.import_options_json, '$.group_mode') = 'diff'
  AND json_extract(m.value, '$.selected') = 1
GROUP BY i.id, json_extract(m.value, '$.item_id');
CREATE INDEX temp.idx_intake_pages_item ON intake_pages(item_id);
WITH candidates AS (
    SELECT p.intake_id, MIN(it.diff_cover_id) AS cover
    FROM intake_pages p LEFT JOIN items it ON it.id = p.item_id AND it.deleted_at IS NULL
    GROUP BY p.intake_id
    HAVING COUNT(*) = COUNT(it.diff_cover_id) AND MIN(it.diff_cover_id) = MAX(it.diff_cover_id)
       AND COUNT(*) = (SELECT COUNT(*) FROM items g
                       WHERE g.diff_cover_id = it.diff_cover_id AND g.deleted_at IS NULL)
), unambiguous AS (
    SELECT cover, MIN(intake_id) AS intake_id FROM candidates GROUP BY cover HAVING COUNT(*) = 1
), ranked AS MATERIALIZED (
    SELECT g.id, ROW_NUMBER() OVER (PARTITION BY g.diff_cover_id ORDER BY
        (g.id = g.diff_cover_id) DESC, p.page, g.created_at DESC, g.id DESC) - 1 AS position
    FROM items g LEFT JOIN unambiguous u ON u.cover = g.diff_cover_id
    LEFT JOIN intake_pages p ON p.intake_id = u.intake_id AND p.item_id = g.id
    WHERE g.diff_cover_id IS NOT NULL AND g.deleted_at IS NULL
)
UPDATE items SET diff_position = ranked.position FROM ranked WHERE items.id = ranked.id;
DROP TABLE intake_pages;
