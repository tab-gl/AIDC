-- AIDC baseline schema.
--
-- This migration is written to be idempotent: every statement uses IF NOT EXISTS (or an
-- equivalent guard) so it can run safely against two targets:
--
--   1. The live Ace ID Supabase project, where these tables were provisioned before the
--      backend source lived in this repository. There it is a no-op that simply records
--      the baseline in `_sqlx_migrations`.
--   2. A fresh PostgreSQL database (CI, local development), where it creates the full
--      AIDC schema from scratch.
--
-- The identity-provider tables (`aceid_*`) are owned by the Ace ID service and are
-- intentionally NOT created or modified here. AIDC only reads `aceid_users`,
-- `aceid_sessions`, `aceid_consents` and `aceid_auth_events`, and writes the client
-- registry rows it owns in `aceid_clients`. On a fresh database, tests bootstrap
-- minimal stand-ins for the referenced identity tables (see tests/common/mod.rs).
--
-- Ownership and tenant isolation: every AIDC table is keyed back to `applications`,
-- which is owned by `applications.owner_id` -> `aceid_users(id)`. All queries in the
-- backend filter by the authenticated developer's user id, and row level security is
-- enabled without policies so only the privileged server role (the connection in
-- AIDC_DATABASE_URL) can touch these tables; the anon/authenticated API roles cannot.

CREATE TABLE IF NOT EXISTS aidc_schema_migrations (
    version text PRIMARY KEY,
    applied_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS applications (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    name text NOT NULL,
    description text,
    client_id text NOT NULL UNIQUE
        REFERENCES aceid_clients (client_id) ON UPDATE CASCADE ON DELETE RESTRICT,
    application_type text NOT NULL DEFAULT 'web'
        CHECK (application_type IN ('web', 'native')),
    origin_url text,
    status text NOT NULL DEFAULT 'active',
    owner_id uuid NOT NULL
        REFERENCES aceid_users (id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS redirect_uris (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    application_id uuid NOT NULL
        REFERENCES applications (id) ON DELETE CASCADE,
    uri text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (application_id, uri)
);

CREATE TABLE IF NOT EXISTS application_credentials (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    application_id uuid NOT NULL
        REFERENCES applications (id) ON DELETE CASCADE,
    secret_hash text NOT NULL UNIQUE,
    secret_prefix text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    last_used_at timestamptz,
    revoked_at timestamptz
);

CREATE TABLE IF NOT EXISTS application_scopes (
    application_id uuid NOT NULL
        REFERENCES applications (id) ON DELETE CASCADE,
    scope text NOT NULL,
    PRIMARY KEY (application_id, scope)
);

CREATE TABLE IF NOT EXISTS application_branding (
    application_id uuid PRIMARY KEY
        REFERENCES applications (id) ON DELETE CASCADE,
    display_name text,
    logo_url text,
    accent_color text,
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS application_activity (
    id bigserial PRIMARY KEY,
    application_id uuid NOT NULL
        REFERENCES applications (id) ON DELETE CASCADE,
    event_type text NOT NULL,
    success boolean NOT NULL DEFAULT true,
    metadata jsonb NOT NULL DEFAULT '{}'::jsonb,
    created_at timestamptz NOT NULL DEFAULT now()
);

-- Console sessions for signed-in developers. Tokens are random; only their SHA-256
-- hash is stored. `developer_id` references the Ace ID user (the developer's own
-- identity), so signing in never fabricates a local user record.
CREATE TABLE IF NOT EXISTS sessions (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    token_hash text NOT NULL UNIQUE,
    developer_id uuid NOT NULL
        REFERENCES aceid_users (id) ON DELETE CASCADE,
    email text,
    name text,
    csrf_token text NOT NULL,
    expires_at timestamptz NOT NULL,
    last_seen_at timestamptz NOT NULL DEFAULT now(),
    created_at timestamptz NOT NULL DEFAULT now()
);

-- Row level security: enabled with no policies. The privileged server role used by
-- this backend bypasses RLS; the Supabase anon/authenticated roles (PostgREST) get
-- zero access to console data. This mirrors the policy posture already applied to
-- `applications` on the live project.
ALTER TABLE applications ENABLE ROW LEVEL SECURITY;
ALTER TABLE redirect_uris ENABLE ROW LEVEL SECURITY;
ALTER TABLE application_credentials ENABLE ROW LEVEL SECURITY;
ALTER TABLE application_scopes ENABLE ROW LEVEL SECURITY;
ALTER TABLE application_branding ENABLE ROW LEVEL SECURITY;
ALTER TABLE application_activity ENABLE ROW LEVEL SECURITY;
ALTER TABLE sessions ENABLE ROW LEVEL SECURITY;
ALTER TABLE aidc_schema_migrations ENABLE ROW LEVEL SECURITY;
