-- Hide completed channel records without removing their delivery evidence or deduplication keys.
ALTER TABLE internal_events ADD COLUMN history_hidden_at INTEGER;
CREATE INDEX idx_channel_events_visible ON internal_events(created_at DESC, id DESC)
    WHERE history_hidden_at IS NULL;
