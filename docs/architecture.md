# Architecture

## System diagram

```mermaid
flowchart LR
    subgraph Client
        UI["React + Vite SPA<br/>console.ace-base.cc"]
    end

    subgraph FrontendHost["Vercel (free tier)"]
        PROXY["same-origin /api and /auth proxy<br/>lib/vercel-proxy.js → api/*"]
    end

    subgraph BackendHost["Render Free web service (Docker)"]
        API["aidc-backend<br/>Axum + Tokio + Tower-HTTP"]
    end

    subgraph Database["Supabase PostgreSQL (free tier)"]
        AIDC[("AIDC tables: applications,<br/>redirect_uris, application_credentials,<br/>application_scopes, application_branding,<br/>application_activity, sessions")]
        ID[("Ace ID identity tables:<br/>aceid_users, aceid_clients, aceid_sessions,<br/>aceid_consents, aceid_auth_events")]
    end

    subgraph Identity["Ace ID — identity.ace-base.cc"]
        OIDC["OIDC provider<br/>code flow + PKCE + RS256"]
    end

    UI -->|fetch /api, /auth| PROXY
    PROXY -->|https + X-Forwarded-For| API
    API -->|SQLx pooled runtime queries| AIDC
    API -->|read identities| ID
    UI -->|redirect, form_post| OIDC
    API -->|code exchange, ID token verify, JWKS| OIDC
    API -->|SSRF-guarded probes| APPS["Developer applications<br/>(public HTTPS endpoints)"]
```

The console is served by Vercel at its own origin; all backend traffic goes
through the same-origin proxy (`/api/*`, `/auth/*`) so cookies are first-party
and the SPA needs no backend secret. The backend container runs on Render Free
with a managed TLS endpoint; it talks to the shared Supabase project where the
AIDC schema coexists with the Ace ID identity schema (same database, separate
table namespaces; queries never cross the ownership boundary except to resolve
identity data the console is allowed to read).

## Request pipeline (Axum)

```
TraceLayer → CORS (credentialed) → Timeout (30s) → CatchPanic →
RequestId (x-request-id) → SecurityHeaders → RateLimit (per IP) →
Router
 ├─ /auth/*        csrf_guard (Origin check; token check on logout)
 ├─ /api/*         require_auth → csrf_guard (mutations)
 │    ├─ /api/me, /api/applications…, /api/activity,
 │    │  /api/analytics/*, /api/integration/discovery,
 │    │  /api/users/search, /api/health
 └─ /healthz, /readyz (unauthenticated probes)
```

## Module map (`backend/src`)

| Module | Responsibility |
| --- | --- |
| `config.rs` | Environment configuration with validation. |
| `database.rs` | SQLx pool (connect timeout, idle timeout, pool size) + startup migration runner. |
| `state.rs` | Shared application state: pool, config, OIDC client, rate limiter, discovery status cache. |
| `models.rs` | Wire types matching `src/types.ts` exactly (camelCase everywhere). |
| `error.rs` | `ApiError` → `{ error, code }` JSON; SQLx/constraint mapping to stable codes. |
| `auth/oidc.rs` | Ace ID adapter over the official `ace-id` crate: discovery cache, PKCE login URL, code exchange, ID-token verification (issuer/audience/exp/nonce, RS256). |
| `auth/session.rs` | Console session lifecycle: SHA-256 token hash, rotation, revocation, HttpOnly cookies. |
| `auth/csrf.rs` | Double-submit CSRF tokens bound server-side to the session + Origin allowlist. |
| `middleware/` | `require_auth`, `csrf_guard`, per-IP token-bucket rate limiting, security headers, client IP extraction. |
| `applications/` | CRUD, quotas, redirect-URI validation (HTTPS/loopback), scope validation, ACE client registry sync (`client_registry.rs`). |
| `credentials/` | `aidcs_`-prefixed console credentials: sha256-hex secret hash + 18-char prefix, rotate (double-window grace), revoke. |
| `branding/` | Logo upload (data URL, ≤256 KB PNG/JPEG/WebP/SVG, magic-sniffed), colour normalisation `#RRGGBB`. |
| `activity/` | Per-application activity feed + global activity with `uptime.check` exclusion. |
| `analytics/` | Login trend bucketing (success/failure classification) and operations (sessions + uptime summary). |
| `users/` | Developer directory search (ILIKE with escaped patterns). |
| `monitoring/` | SSRF-safe uptime prober: strict HTTPS (HTTP loopback allowed for local dev), literal + DNS validation, rebinding defence, redirect-free client, bounded reads, per-day uptime summaries. |
| `routes/` | Thin HTTP layer: extractors → service modules → `IntoResponse`. |

## Authentication and session flow

1. `GET /auth/login` builds the authorization URL with `state`, `nonce`, PKCE
   `code_challenge` (S256) and parks them in a sealed (AES-256-GCM via
   `AIDC_SESSION_SECRET`) `aidc_oauth` HttpOnly cookie; `303` to Ace ID.
2. `GET /auth/callback` validates the transaction cookie, `state`, optional
   `iss` response parameter and provider errors, exchanges the code (PKCE
   verifier), verifies the ID token (RS256 + JWKS, issuer, audience, exp with
   60 s tolerance, nonce), upserts `aceid_users` from verified `sub`/`email`
   claims only.
3. A new console session is created (previous sessions are revoked — session
   rotation), `aidc_session` (HttpOnly, Secure, SameSite=Lax) and `aidc_csrf`
   (JS-readable double-submit partner) are set, and the browser lands on `/`.
4. Mutating requests carry `X-CSRF-Token` mirroring `aidc_csrf`; the backend
   verifies the token against the server-side session binding and the request
   `Origin`/`Referer` against the allowlist before touching state.

Frontend-supplied identities are never trusted: every handler resolves the
caller from the session cookie, and every resource query is scoped to that
caller's ownership.
