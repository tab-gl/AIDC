# AIDC environment variables

Copy to `.env` (local) or configure as service environment (production).
All `AIDC_*` variables are read by the Rust backend. Frontend variables are
build-time `VITE_*` values and must never contain secrets.

## Backend (aidc-backend)

| Variable | Required | Default | Purpose |
| --- | --- | --- | --- |
| `AIDC_DATABASE_URL` | yes | — | PostgreSQL connection string (Supabase pooler in production). |
| `AIDC_PUBLIC_ORIGIN` | yes | — | Console origin, e.g. `https://console.ace-base.cc`. Used for OAuth callbacks, CSRF origin checks, redirect URI allowlist. |
| `AIDC_OIDC_CLIENT_ID` | yes | — | Ace ID client id (e.g. `aid-console`). |
| `AIDC_OIDC_CLIENT_SECRET` | no | — | Confidential-client secret. When unset the console runs as a public client (PKCE S256, `token_endpoint_auth_method=none`), which is the deployed model. |
| `AIDC_ISSUER` | no | `https://identity.ace-base.cc` | Ace ID issuer URL. |
| `AIDC_SESSION_SECRET` | yes | — | ≥32 chars, used to seal the OAuth transaction cookie (AES-256-GCM). Rotate by deploying a new value; active logins stay valid. |
| `AIDC_BIND_ADDR` | no | `0.0.0.0:8080` | Listen address. Leave unset on Reverhost/Heroku-style hosts. |
| `PORT` | no | — | Platform-assigned port (Reverhost). When `AIDC_BIND_ADDR` is unset the backend binds `0.0.0.0:$PORT`. |
| `AIDC_ALLOWED_ORIGINS` | no | public origin | Comma-separated extra origins allowed by CORS + CSRF. |
| `AIDC_TRUST_PROXY` | no | `false` | Set `true` behind the Vercel proxy / Render to honour `X-Forwarded-For` for rate limiting. |
| `AIDC_COOKIE_SECURE` | no | `true` in production | `false` for local HTTP dev. |
| `AIDC_SESSION_TTL_HOURS` | no | `168` | Console session lifetime (7 days). |
| `AIDC_MAX_APPLICATIONS` | no | `7` | Per-owner application quota (matches frontend limit). |
| `AIDC_MAX_REDIRECT_URIS` | no | `20` | Per-application redirect URI cap. |
| `AIDC_RATE_LIMIT_PER_MINUTE` | no | `300` | Global per-IP request budget. |
| `AIDC_AUTH_RATE_LIMIT_PER_MINUTE` | no | `20` | Per-IP budget for `/auth/*`. |
| `AIDC_UPTIME_RATE_LIMIT_PER_MINUTE` | no | `10` | Per-IP budget for on-demand uptime checks. |
| `AIDC_MAX_BODY_BYTES` | no | `65536` | Request size limit. |
| `AIDC_CLIENT_SECRET_SYNC` | no | `record_only` | `record_only` keeps the `aceid_clients.client_secret` envelope untouched on credential rotation (see `docs/blockers.md`); `plaintext` stores the raw secret (development only). |
| `RUST_LOG` | no | `aidc_backend=info,tower_http=info` | Tracing filter. |

## Frontend (build time)

| Variable | Example | Purpose |
| --- | --- | --- |
| `VITE_APP_ORIGIN` | `https://console.ace-base.cc` | Origin the console is served from (used for absolute links). |

## Test tooling (CI / local `cargo test`)

| Variable | Purpose |
| --- | --- |
| `AIDC_TEST_DATABASE_URL` | Disposable PostgreSQL database for integration tests. The suite refuses to run against a database that already carries the full Ace ID identity schema. |
