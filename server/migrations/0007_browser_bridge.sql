CREATE TABLE browser_devices (
    device_id TEXT PRIMARY KEY,
    owner_user_id INTEGER NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    created_at INTEGER NOT NULL
);

CREATE INDEX idx_browser_devices_owner_user_id ON browser_devices(owner_user_id);

CREATE TABLE browser_connections (
    device_id TEXT NOT NULL,
    provider TEXT NOT NULL,
    auth_state TEXT NOT NULL,
    account_label TEXT,
    last_synced_at INTEGER NOT NULL,
    last_verified_at INTEGER,
    PRIMARY KEY (device_id, provider),
    FOREIGN KEY (device_id) REFERENCES browser_devices(device_id) ON DELETE CASCADE
);
