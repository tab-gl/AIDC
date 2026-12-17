# AIDC backend

Rust service powering the AIDC developer console: Axum + Tokio + SQLx +
Tower(-HTTP), PostgreSQL, real Ace ID OIDC (authorization code + PKCE via the
official `ace-id` crate). The React frontend in the repository root talks to
this service through a same-origin `/api` + `/auth` proxy.

## Layout

| Path | Purpose |
| --- | --- |
| `src/main.rs` | Entry point: config validation, tracing, graceful shutdown. |
| `src/lib.rs` | `build_app` — pool, migrations, router assembly. |
| `src/config.rs` | `AIDC_*` environment configuration. |
| `src/routes/` | HTTP layer (auth, applications, activity, analytics, users, integration, health). |
| `src/auth/` | OIDC adapter, session lifecycle, CSRF. |
| `src/applications/` | CRUD + ACE client registry sync + validation. |
| `src/credentials/`, `src/branding/`, `src/activity/`, `src/analytics/`, `src/users/`, `src/monitoring/` | Domain modules (see `docs/architecture.md`). |
| `migrations/` | Versioned, idempotent, non-destructive SQLx migrations. |
| `tests/` | Integration suites against real PostgreSQL + provider-contract tests. |

## Local development

```bash
# 1. PostgreSQL (any local instance or a disposable container)
docker run --rm -p 5432:5432 -e POSTGRES_PASSWORD=aidc -e POSTGRES_DB=aidc_dev postgres:17

# 2. Environment
cp backend/.env.example backend/.env    # edit AIDC_DATABASE_URL etc.

# 3. Run (migrations apply on startup); the Vite dev server proxies /api and
#    /auth to :3000, so bind there for local development
cd backend && AIDC_BIND_ADDR=127.0.0.1:3000 cargo run

# 4. Frontend (separate terminal)
npm install && npm run dev
```

The console supports plain-http loopback development: set
`AIDC_PUBLIC_ORIGIN=http://localhost:5173`, `AIDC_COOKIE_SECURE=false`,
`AIDC_BIND_ADDR=127.0.0.1:3000`.

## Tests

```bash
export AIDC_TEST_DATABASE_URL=postgres://aidc:aidc@127.0.0.1:5432/aidc_test
cargo test --all-features
```

The harness refuses to run against a database that already carries the full
Ace ID identity schema (production). CI runs the same suite on GitHub Actions
(`.github/workflows/backend.yml`) with a real PostgreSQL service container,
plus `cargo fmt --check`, `cargo clippy --D warnings`, and `cargo audit`.

## Production

Multi-stage `Dockerfile` (non-root, HEALTHCHECK `/healthz`). Deployment
targets and env vars: `docs/deployment.md`, `docs/environment-variables.md`.
Security model and SSRF posture: `docs/security.md`. Known gaps:
`docs/blockers.md`.
