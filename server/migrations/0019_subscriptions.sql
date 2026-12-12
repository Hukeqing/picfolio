CREATE TABLE subscriptions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    owner_user_id INTEGER NOT NULL REFERENCES users(id),
    provider TEXT NOT NULL,
    subject_type TEXT NOT NULL,
    external_id TEXT NOT NULL,
    display_name TEXT,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1)),
    config_json TEXT NOT NULL CHECK(json_valid(config_json) AND json_type(config_json) = 'object'),
    state_json TEXT NOT NULL CHECK(json_valid(state_json) AND json_type(state_json) = 'object'),
    next_scan_at INTEGER,
    version INTEGER NOT NULL DEFAULT 0 CHECK(version >= 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE(owner_user_id, provider, subject_type, external_id)
);
CREATE INDEX idx_subscriptions_due ON subscriptions(provider, next_scan_at, id) WHERE enabled = 1 AND next_scan_at IS NOT NULL;
CREATE INDEX idx_subscriptions_owner_created ON subscriptions(owner_user_id, created_at, id);
CREATE TABLE subscription_intakes (
    subscription_id INTEGER NOT NULL REFERENCES subscriptions(id),
    intake_id INTEGER NOT NULL REFERENCES intakes(id) ON DELETE CASCADE,
    PRIMARY KEY(subscription_id, intake_id)
);
CREATE INDEX idx_subscription_intakes_intake ON subscription_intakes(intake_id, subscription_id);
