CREATE TABLE item_fingerprints (
    item_id INTEGER PRIMARY KEY REFERENCES items(id) ON DELETE CASCADE,
    algorithm_version INTEGER NOT NULL,
    fingerprint BLOB,
    attempts INTEGER NOT NULL DEFAULT 0,
    retry_at INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE item_similarity_pairs (
    item_id_a INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    item_id_b INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    algorithm_version INTEGER NOT NULL,
    score INTEGER,
    discovered_at INTEGER NOT NULL,
    ignored_at INTEGER,
    ignored_by INTEGER,
    PRIMARY KEY(item_id_a,item_id_b),
    CHECK(item_id_a < item_id_b)
) WITHOUT ROWID;
CREATE INDEX similarity_reverse ON item_similarity_pairs(item_id_b,item_id_a);
INSERT INTO config(key,value) VALUES('similarity_revision','0');

CREATE TRIGGER similarity_membership AFTER UPDATE OF deleted_at,diff_cover_id ON items
WHEN OLD.deleted_at IS NOT NEW.deleted_at OR OLD.diff_cover_id IS NOT NEW.diff_cover_id
BEGIN
    DELETE FROM item_fingerprints WHERE item_id=NEW.id AND OLD.deleted_at IS NOT NULL AND NEW.deleted_at IS NULL;
    UPDATE config SET value=value+1 WHERE key='similarity_revision';
END;
CREATE TRIGGER similarity_purge BEFORE DELETE ON items BEGIN
    DELETE FROM item_fingerprints WHERE item_id=OLD.id;
    DELETE FROM item_similarity_pairs WHERE item_id_a=OLD.id OR item_id_b=OLD.id;
    UPDATE config SET value=value+1 WHERE key='similarity_revision';
END;
