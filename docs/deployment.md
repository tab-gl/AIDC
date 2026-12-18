# Deployment guide

Target stack: **Vercel** (frontend + same-origin proxy) + **Reverhost Free**
(Rust backend container, `reverhost.com`) + **Supabase Free PostgreSQL**
(application + identity data), DNS on **Cloudflare**. See `docs/free-tier.md`
for the provider comparison.

## 1. Database (Supabase)

The backend works with the existing shared project (`ace-id`): the AIDC schema
already coexists with the Ace ID identity schema there, and the baseline
migrations reproduce exactly that shape (idempotent `CREATE TABLE IF NOT
 EXISTS`, no destructive statements, `aidc_schema_migrations` recorded with the
historical `2026-11-13-001` ids).

Connection string (Settings → Database):

- pooled (recommended): `postgres://<user>:<pass>@<region>.pooler.supabase.com:6543/postgres`
- direct (migrations): `postgres://<user>:<pass>@<region>.pooler.supabase.com:5432/postgres`

## 2. Backend (Reverhost)

Reverhost (https://reverhost.com) runs one Docker container per app on its free
plan (256 MB RAM / 0.5 CPU, sleeps after 1 h idle, custom domains + automatic
TLS, no credit card). The app is uploaded and built from `backend/Dockerfile`
with the `rever` CLI — the repo's `scripts/deploy-reverhost.sh` runs the whole
flow:

1. Install the CLI and log in (one-time):
   `curl -fsSL https://reverhost.com/install.sh | sh` then `rever login`.
2. Copy `backend/.env.example` → `backend/.env.production` (gitignored) and
   fill in the values from `docs/environment-variables.md` — in particular:

   | Key | Value |
   | --- | --- |
   | `AIDC_DATABASE_URL` | pooled Supabase URL (§1) |
   | `AIDC_PUBLIC_ORIGIN` | `https://console.ace-base.cc` |
   | `AIDC_OIDC_CLIENT_ID` | `aid-console` |
   | `AIDC_ISSUER` | `https://identity.ace-base.cc` (default) |
   | `AIDC_SESSION_SECRET` | 32+ random chars (`openssl rand -base64 48`) |
   | `AIDC_TRUST_PROXY` | `true` |
   | `AIDC_COOKIE_SECURE` | `true` |

   Do **not** set `AIDC_BIND_ADDR`: Reverhost assigns `PORT` and the backend
   listens on `0.0.0.0:$PORT` automatically.
3. Deploy: `scripts/deploy-reverhost.sh` (or run the `rever` commands it wraps:
   `projects create`, `build dockerfile set -f Dockerfile`, `env import`,
   `deploy`).
4. Optional custom domain: `REVER_DOMAIN=api.console.ace-base.cc scripts/deploy-reverhost.sh`
   (or `rever domains add api.console.ace-base.cc`), then point DNS at the
   record the CLI prints and `rever domains verify …`.
5. Smoke-check `https://<app-host>/healthz` and `/readyz`, then set
   `AIDC_BACKEND_URL` in Vercel (§3).

Env values reach the container as plain runtime env and are never baked into
the image. `rever deployments log` shows build and runtime logs; `rever start`
wakes a sleeping app.

## 3. Frontend (Vercel)

The project is already deployed (`aidc` team project, production alias
`console.ace-base.cc`). Required environment:

| Key | Value |
| --- | --- |
| `AIDC_BACKEND_URL` | Reverhost app origin (bare https origin), e.g. `https://aidc-<id>.easyhost.fun` or `https://api.console.ace-base.cc` |
| `VITE_APP_ORIGIN` | `https://console.ace-base.cc` |

The serverless proxy (`api/proxy.js`, `api/auth-proxy.js`, `lib/vercel-proxy.js`)
forwards `/api/*` and `/auth/*` to `AIDC_BACKEND_URL`, passing
`X-Forwarded-For`; cookies stay first-party.

### Docker / Reverhost alternative

The root `Dockerfile` builds the frontend and runs `node server.mjs`, which serves
`dist/` and proxies `/api` + `/auth` to `AIDC_BACKEND_URL`. This path needs no
`vercel.json`, `api/*.js` or `lib/vercel-proxy.js`. Set `AIDC_BACKEND_URL` on the
frontend service to the backend's bare HTTPS origin and leave
`VITE_AIDC_API_BASE_URL` empty; the container health-checks `/healthz`. Static text
assets and proxied JSON responses are gzipped on demand (hashed assets are compressed
once per process and reused), which cuts the initial download by roughly 70%.

`render.yaml` is the static-site fallback for hosts that cannot run the Node
server. A static publish serves `dist/` only, so `/auth/login` and
`/auth/callback` resolve to a 404 and the Ace ID redirect lands on "Not found"
instead of a session cookie — do not use it for the console.

## 4. DNS (Cloudflare)

- `console.ace-base.cc` → CNAME `cname.vercel-dns.com` (proxied)
- Leave TLS mode **Full (strict)**; Vercel and Render both terminate TLS.

## 5. Ace ID client

The console client (`aid-console`) must allow:

- redirect URI: `https://console.ace-base.cc/auth/callback` (and `http://localhost:5173/auth/callback` for dev)
- scopes: `openid profile email`
- `response_types`: `code`, PKCE S256; `token_endpoint_auth_method`: `none` (public) or `client_secret_basic` (if `AIDC_OIDC_CLIENT_SECRET` is set)
- origin: `https://console.ace-base.cc`

Registration is synced automatically when applications are created or their
redirect URIs change (see `docs/blockers.md` for the secret-envelope limitation).

## 6. Deploy checklist

- [ ] `backend/.env.example` copied to Render env
- [ ] `/healthz` 200, `/readyz` 200
- [ ] `https://console.ace-base.cc/auth/login` redirects to Ace ID and back
- [ ] Application CRUD round-trip works end-to-end
- [ ] CI green on the release PR (`Backend` + `Validate frontend`)
