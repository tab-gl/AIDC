# Deployment guide

Target stack: **Vercel** (frontend + same-origin proxy) + **Render Free** (Rust
backend container) + **Supabase Free PostgreSQL** (application + identity data),
DNS on **Cloudflare**. See `docs/free-tier.md` for the provider comparison.

## 1. Database (Supabase)

The backend works with the existing shared project (`ace-id`): the AIDC schema
already coexists with the Ace ID identity schema there, and the baseline
migrations reproduce exactly that shape (idempotent `CREATE TABLE IF NOT
 EXISTS`, no destructive statements, `aidc_schema_migrations` recorded with the
historical `2026-11-13-001` ids).

Connection string (Settings → Database):

- pooled (recommended): `postgres://<user>:<pass>@<region>.pooler.supabase.com:6543/postgres`
- direct (migrations): `postgres://<user>:<pass>@<region>.pooler.supabase.com:5432/postgres`

## 2. Backend (Render)

1. Create a **Web Service** from this repository:
   - Runtime: **Docker** — set the Dockerfile path to `backend/Dockerfile`
     (context `backend/`), matching the `aidc-backend` service in `render.yaml`
   - Instance type: **Free**
   - Health check path: `/healthz`
2. Environment (see `docs/environment-variables.md` for the full table):

   | Key | Value |
   | --- | --- |
   | `AIDC_DATABASE_URL` | pooled Supabase URL |
   | `AIDC_PUBLIC_ORIGIN` | `https://console.ace-base.cc` |
   | `AIDC_OIDC_CLIENT_ID` | `aid-console` |
   | `AIDC_ISSUER` | `https://identity.ace-base.cc` |
   | `AIDC_SESSION_SECRET` | 32+ random chars (generate: `openssl rand -base64 48`) |
   | `AIDC_TRUST_PROXY` | `true` |
   | `AIDC_COOKIE_SECURE` | `true` |

3. Deploy. Confirm `https://<service>.onrender.com/healthz` and `/readyz`.

`render.yaml` in this repo describes the same service for Blueprint deploys.

## 3. Frontend (Vercel)

The project is already deployed (`aidc` team project, production alias
`console.ace-base.cc`). Required environment:

| Key | Value |
| --- | --- |
| `AIDC_BACKEND_URL` | Render backend origin (bare https origin), e.g. `https://aidc-backend.onrender.com` |
| `VITE_APP_ORIGIN` | `https://console.ace-base.cc` |

The serverless proxy (`api/proxy.js`, `api/auth-proxy.js`, `lib/vercel-proxy.js`)
forwards `/api/*` and `/auth/*` to `AIDC_BACKEND_URL`, passing
`X-Forwarded-For`; cookies stay first-party.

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
