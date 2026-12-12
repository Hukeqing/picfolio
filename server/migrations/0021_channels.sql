-- Keep UUID identities and all existing events; extend their execution protocol.
CREATE TABLE internal_events_next (
 id TEXT PRIMARY KEY, operation_id TEXT NOT NULL, kind TEXT NOT NULL,
 schema_version INTEGER NOT NULL DEFAULT 1, actor_id INTEGER NOT NULL,
 payload_json TEXT NOT NULL CHECK(length(CAST(payload_json AS BLOB)) <= 65536),
 occurred_at INTEGER NOT NULL, trigger_at INTEGER NOT NULL, next_attempt_at INTEGER,
 status TEXT NOT NULL CHECK(status IN ('pending','processing','retrying','waiting','succeeded','skipped','failed')),
 retry_count INTEGER NOT NULL DEFAULT 0, max_retries INTEGER NOT NULL CHECK(max_retries BETWEEN 0 AND 10),
 consumers_json TEXT NOT NULL CHECK(length(CAST(consumers_json AS BLOB)) <= 32768),
 lease_id TEXT, last_error_code TEXT, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, finished_at INTEGER,
 parent_event_id TEXT, dedupe_key TEXT UNIQUE, expires_at INTEGER,
 version INTEGER NOT NULL DEFAULT 0, retain INTEGER NOT NULL DEFAULT 0
);
INSERT INTO internal_events_next (id,operation_id,kind,schema_version,actor_id,payload_json,occurred_at,trigger_at,next_attempt_at,status,retry_count,max_retries,consumers_json,lease_id,last_error_code,created_at,updated_at,finished_at)
 SELECT id,operation_id,kind,schema_version,actor_id,payload_json,occurred_at,trigger_at,next_attempt_at,status,retry_count,max_retries,consumers_json,lease_id,last_error_code,created_at,updated_at,finished_at FROM internal_events;
DROP TABLE internal_events;
ALTER TABLE internal_events_next RENAME TO internal_events;
CREATE INDEX idx_internal_events_due ON internal_events(next_attempt_at,id) WHERE status IN ('pending','retrying','waiting');
CREATE INDEX idx_internal_events_processing ON internal_events(lease_id) WHERE status='processing';
CREATE INDEX idx_internal_events_finished ON internal_events(finished_at,id) WHERE status IN ('succeeded','skipped','failed');
CREATE INDEX idx_internal_events_operation ON internal_events(operation_id);
CREATE INDEX idx_internal_events_channel ON internal_events(json_extract(payload_json,'$.ChannelSendRequested.channel_id'),created_at,id) WHERE kind='channel_send_requested';
CREATE INDEX idx_internal_events_room ON internal_events(json_extract(payload_json,'$.ChannelSendRequested.room_id'),created_at,id) WHERE kind='channel_send_requested';
CREATE TABLE message_channels (
 id INTEGER PRIMARY KEY AUTOINCREMENT, provider TEXT NOT NULL CHECK(provider='telegram'), external_bot_id TEXT NOT NULL,
 name TEXT NOT NULL, owner_user_id INTEGER NOT NULL, enabled INTEGER NOT NULL DEFAULT 0,
 encrypted_credentials TEXT NOT NULL, config_json TEXT NOT NULL DEFAULT '{}', state_json TEXT NOT NULL DEFAULT '{}',
 version INTEGER NOT NULL DEFAULT 0, deleted_at INTEGER, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
 UNIQUE(provider,external_bot_id)
);
CREATE TABLE channel_rooms (
 id INTEGER PRIMARY KEY AUTOINCREMENT, channel_id INTEGER NOT NULL REFERENCES message_channels(id),
 kind TEXT NOT NULL CHECK(kind IN ('private','group','channel','topic')), external_id TEXT NOT NULL, sub_id TEXT NOT NULL DEFAULT '',
 name TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 0, config_json TEXT NOT NULL DEFAULT '{}', state_json TEXT NOT NULL DEFAULT '{}',
 version INTEGER NOT NULL DEFAULT 0, deleted_at INTEGER, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
 UNIQUE(channel_id,kind,external_id,sub_id)
);
CREATE TABLE channel_subscriptions (
 id INTEGER PRIMARY KEY AUTOINCREMENT, room_id INTEGER NOT NULL REFERENCES channel_rooms(id), name TEXT NOT NULL,
 creator_id INTEGER NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, triggers_json TEXT NOT NULL,
 condition_json TEXT NOT NULL, template TEXT NOT NULL, media_mode TEXT NOT NULL CHECK(media_mode IN ('preview','original')),
 version INTEGER NOT NULL DEFAULT 0, revision INTEGER NOT NULL DEFAULT 0, deleted_at INTEGER,
 created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
CREATE INDEX idx_channel_rooms_channel ON channel_rooms(channel_id,id) WHERE deleted_at IS NULL;
CREATE INDEX idx_channel_subscriptions_room ON channel_subscriptions(room_id,enabled,id) WHERE deleted_at IS NULL;
