ALTER TABLE external_credentials ADD COLUMN sync_enabled INTEGER NOT NULL DEFAULT 0 CHECK(sync_enabled IN (0,1));
ALTER TABLE external_credentials ADD COLUMN sync_config_json TEXT NOT NULL DEFAULT '{"v":1,"initial_limit":0}' CHECK(json_valid(sync_config_json) AND json_type(sync_config_json)='object');
ALTER TABLE external_credentials ADD COLUMN sync_state_json TEXT NOT NULL DEFAULT '{"v":1}' CHECK(json_valid(sync_state_json) AND json_type(sync_state_json)='object');
ALTER TABLE external_credentials ADD COLUMN next_sync_at INTEGER;
CREATE INDEX idx_credentials_sync_due ON external_credentials(next_sync_at,id) WHERE sync_enabled=1 AND next_sync_at IS NOT NULL;
-- Queue summaries survive removal of the old subscription catalog.
UPDATE intakes SET metadata_json=json_set(metadata_json,'$.author_name',
    (SELECT display_name FROM subscriptions s WHERE s.owner_user_id=intakes.owner_user_id AND s.provider=intakes.provider AND s.subject_type='author' AND s.external_id=COALESCE(json_extract(intakes.metadata_json,'$.author_key'),json_extract(intakes.metadata_json,'$.expected_author_key'),intakes.origin_key) AND s.display_name IS NOT NULL LIMIT 1))
WHERE json_extract(metadata_json,'$.author_name') IS NULL AND EXISTS(SELECT 1 FROM subscriptions s WHERE s.owner_user_id=intakes.owner_user_id AND s.provider=intakes.provider AND s.subject_type='author' AND s.external_id=COALESCE(json_extract(intakes.metadata_json,'$.author_key'),json_extract(intakes.metadata_json,'$.expected_author_key'),intakes.origin_key) AND s.display_name IS NOT NULL);
UPDATE intakes SET metadata_json=json_set(metadata_json,'$.author_key',origin_key)
WHERE provider='pixiv' AND origin_key IS NOT NULL AND origin_key<>'' AND origin_key NOT GLOB '*[^0-9]*' AND json_extract(metadata_json,'$.author_key') IS NULL;
UPDATE intakes SET metadata_json=json_set(metadata_json,'$.credential_id',(SELECT id FROM external_credentials c WHERE c.owner_user_id=intakes.owner_user_id AND c.provider=intakes.provider AND c.is_default=1))
WHERE json_extract(metadata_json,'$.credential_id') IS NULL AND EXISTS(SELECT 1 FROM external_credentials c WHERE c.owner_user_id=intakes.owner_user_id AND c.provider=intakes.provider AND c.is_default=1);
