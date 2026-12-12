-- A credential is a platform-defined key/value bundle, not one Cookie/Token.
-- Preserve legacy encrypted bytes and annotate their old AAD/payload format.
CREATE TABLE external_credentials_fields (
    id TEXT PRIMARY KEY NOT NULL,
    owner_user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider TEXT NOT NULL,
    display_name TEXT NOT NULL,
    encrypted_secret TEXT NOT NULL,
    is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0,1)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    version INTEGER NOT NULL DEFAULT 0 CHECK (version >= 0)
);
INSERT INTO external_credentials_fields
    (id,owner_user_id,provider,display_name,encrypted_secret,is_default,created_at,updated_at,version)
SELECT id,owner_user_id,provider,display_name,
       'legacy-' || credential_type || ':' || encrypted_secret,
       is_default,created_at,updated_at,version
FROM external_credentials;
DROP TABLE external_credentials;
ALTER TABLE external_credentials_fields RENAME TO external_credentials;
CREATE INDEX idx_external_credentials_owner_provider
    ON external_credentials(owner_user_id,provider,created_at,id);
CREATE UNIQUE INDEX ux_external_credentials_default
    ON external_credentials(owner_user_id,provider) WHERE is_default=1;
