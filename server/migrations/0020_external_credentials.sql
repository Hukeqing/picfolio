CREATE TABLE external_credentials (
    id TEXT PRIMARY KEY NOT NULL,
    owner_user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider TEXT NOT NULL,
    credential_type TEXT NOT NULL CHECK (credential_type IN ('cookie', 'token')),
    display_name TEXT NOT NULL,
    encrypted_secret TEXT NOT NULL,
    is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0, 1)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    version INTEGER NOT NULL DEFAULT 0 CHECK (version >= 0)
);
CREATE INDEX idx_external_credentials_owner_provider
    ON external_credentials(owner_user_id, provider, created_at, id);
CREATE UNIQUE INDEX ux_external_credentials_default
    ON external_credentials(owner_user_id, provider) WHERE is_default = 1;

-- Preserve existing ciphertext and key. Only these IDs can read v1 envelopes;
-- subsequent secret updates write v2 envelopes bound to the full identity.
INSERT INTO external_credentials
    (id, owner_user_id, provider, credential_type, display_name, encrypted_secret,
     is_default, created_at, updated_at)
SELECT 'legacy-pixiv-' || owner_user_id, owner_user_id, 'pixiv', 'cookie',
       'Pixiv', encrypted_session, 1, updated_at, updated_at
FROM pixiv_credentials;
DROP TABLE pixiv_credentials;
