CREATE INDEX item_fingerprints_due ON item_fingerprints(algorithm_version,retry_at,item_id)
WHERE fingerprint IS NULL;

CREATE VIEW similarity_snapshot_failures AS
SELECT CAST(json_extract(f.value,'$.item_id') AS INTEGER) AS item_id
FROM jobs j, json_each(j.checkpoint,'$.failures') f
WHERE j.id='periodic-snapshot-0' AND json_extract(f.value,'$.abandoned')=1;
