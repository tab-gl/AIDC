# Operations runbook

## Migrations

- Migrations live in `backend/migrations/`, applied by SQLx on startup
  (`sqlx::migrate!`) and tracked in `_sqlx_migrations`.
- They are written to be **idempotent and non-destructive** (`CREATE TABLE IF
  NOT EXISTS`, additive indexes), so deploys against the shared Supabase
  project are safe and re-runnable. Row data and the legacy
  `aidc_schema_migrations` provenance table are never modified.
- Validate on a scratch database in CI: `cargo test migrations_test`
  (plus the full suite) runs against a throwaway PostgreSQL service container.

### Rollback procedure

1. **Application rollback**: redeploy the previous backend image on Render —
   the schema is additive, so the previous binary runs against the current
   schema unchanged (expand/contract discipline: no column is dropped or
   repurposed within the same release).
2. **Schema rollback**: only if a migration is faulty — apply the inverse DDL
   manually (additive migrations are inverted by `DROP` of the objects that
   migration added), then delete its row from `_sqlx_migrations` so the next
   deploy re-applies correctly. Take a Supabase export first (free tier has no
   automated backups).
3. **Credentials**: rotating `AIDC_SESSION_SECRET` only invalidates in-flight
   OAuth transactions (sealed cookies); console sessions stay valid.

## Free-tier survivability

- **Reverhost Free sleeps after 1 h idle** (wake takes seconds). If the console
  must stay warm around the clock, run a cron (e.g. GitHub Actions `schedule`)
  hitting `/healthz` every 50 minutes.
- **Supabase pauses the project after 7 days without queries.** The uptime
  probe of any registered application keeps it alive; otherwise wake it from
  the Supabase dashboard (first query after wake is slow).
- **Egress**: Reverhost does not meter egress on the free plan's fixed limits;
  uptime probes are still capped at 64 KiB per check.

## Rate limits

Per-IP token buckets are process-local (single instance on free tier —
consistent). Tunables: `AIDC_RATE_LIMIT_PER_MINUTE` (global, 300),
`AIDC_AUTH_RATE_LIMIT_PER_MINUTE` (20), `AIDC_UPTIME_RATE_LIMIT_PER_MINUTE`
(10). If the service is ever scaled to multiple instances, move the buckets to
a shared store (the `RateLimiter` trait boundary is `middleware/rate_limit.rs`).

## Health probes

- `/healthz` — liveness (process up); used by the Docker HEALTHCHECK and Render.
- `/readyz` — readiness (pool can execute `SELECT 1`); use for load-balancer
  gating, not for liveness.
- `/api/health` — legacy frontend probe (unauthenticated, JSON `{ok:true}`).

## Log hygiene

Tracing emits method/route/status/duration and request ids
(`x-request-id`); query strings with `code`/`state` are never logged, and
secrets/tokens never appear in logs. `RUST_LOG` controls verbosity.

## Incident: login loops or 401s

1. Check `/readyz` and `rever deployments log` for migration errors.
2. Verify `AIDC_PUBLIC_ORIGIN` matches the browser origin exactly (scheme +
   host + port) — CSRF origin checks and the OAuth `redirect_uri` both depend
   on it.
3. Verify the Ace ID client `aid-console` redirect URI includes
   `{AIDC_PUBLIC_ORIGIN}/auth/callback`.
4. Rotate `AIDC_SESSION_SECRET` only if leakage is suspected (kills in-flight
   logins, not sessions).
