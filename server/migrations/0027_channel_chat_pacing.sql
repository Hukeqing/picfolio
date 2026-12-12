-- One durable pacing clock per Bot and Telegram chat, shared across topics and replies.
CREATE TABLE channel_chat_pacing (
    channel_id INTEGER NOT NULL REFERENCES message_channels(id),
    chat_id TEXT NOT NULL,
    next_send_at INTEGER NOT NULL DEFAULT 0,
    interval_ms INTEGER NOT NULL DEFAULT 0,
    success_count INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (channel_id, chat_id)
);
INSERT INTO channel_chat_pacing(channel_id, chat_id, next_send_at, updated_at)
SELECT channel_id, external_id, MAX(COALESCE(json_extract(state_json, '$.cooldown_until'), 0)), 0
FROM channel_rooms GROUP BY channel_id, external_id;
-- Existing distribution events should not expire merely because pacing creates a backlog.
UPDATE internal_events SET expires_at=NULL
WHERE kind='channel_send_requested' AND status IN ('pending','retrying','waiting')
  AND json_extract(payload_json, '$.ChannelSendRequested.purpose')='distribution';
