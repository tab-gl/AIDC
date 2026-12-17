-- Secondary indexes for the AIDC tables. All statements are idempotent.
--
-- These support the console's read paths: per-application feeds, the owner-scoped
-- application list, credential bookkeeping, session lookup by hash and expiry, and
-- the analytics aggregations over `application_activity`.

CREATE INDEX IF NOT EXISTS applications_owner_id_idx
    ON applications (owner_id, created_at DESC);

CREATE INDEX IF NOT EXISTS redirect_uris_application_id_idx
    ON redirect_uris (application_id);

CREATE INDEX IF NOT EXISTS application_credentials_application_id_idx
    ON application_credentials (application_id, created_at DESC);

CREATE INDEX IF NOT EXISTS application_activity_application_created_idx
    ON application_activity (application_id, created_at DESC);

CREATE INDEX IF NOT EXISTS application_activity_created_idx
    ON application_activity (created_at DESC);

CREATE INDEX IF NOT EXISTS application_activity_type_created_idx
    ON application_activity (event_type, created_at DESC);

CREATE INDEX IF NOT EXISTS sessions_developer_id_idx
    ON sessions (developer_id, created_at DESC);

CREATE INDEX IF NOT EXISTS sessions_expires_at_idx
    ON sessions (expires_at);
