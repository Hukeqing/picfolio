CREATE TABLE pixiv_credentials (
    owner_user_id INTEGER PRIMARY KEY,
    encrypted_session TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    FOREIGN KEY (owner_user_id) REFERENCES users(id) ON DELETE CASCADE
);

DROP INDEX IF EXISTS idx_intakes_origin_device_id;
ALTER TABLE intakes DROP COLUMN origin_device_id;
DROP TABLE browser_connections;
DROP TABLE browser_devices;
