# Security notes and threat model

## Trust boundaries

| Boundary | Controls |
| --- | --- |
| Browser → frontend (Vercel) | Static assets, strict CSP headers (see `render.yaml`/`vercel.json`), no secrets in `VITE_*`. |
| Browser → backend (same-origin proxy) | HttpOnly `aidc_session` cookie (Secure, SameSite=Lax), double-submit CSRF (`aidc_csrf` + `X-CSRF-Token`), server-side token binding, `Origin`/`Referer` allowlist, per-IP rate limits. |
| Backend → Ace ID | Authorization-code flow with PKCE S256, `state` + `nonce`, sealed transaction cookie; ID token verified RS256 against JWKS with issuer/audience/exp checks (60 s clock tolerance); client-side redirect allowlist. |
| Backend → PostgreSQL | Parameterised SQLx queries only; every application-scoped query joins on `owner_id`; cross-tenant access returns 404. No Supabase secrets in frontend. |
| Backend → developer apps (uptime probes) | See SSRF section. |

## Session and identity handling

- Identity is taken **only** from verified ID-token claims (`sub` →
  `aceid_users.id`); frontend-supplied ids are never trusted.
- Session tokens are random 256-bit values; only their SHA-256 hash is stored.
  Sign-in rotates sessions (previous sessions revoked); logout is idempotent
  and clears cookies + revokes the session.
- Unsigned/unverified tokens are never accepted; the only token endpoint is the
  Ace ID code exchange.

## SSRF posture (uptime monitoring)

`monitoring::validate_probe_target` is the single gate for outbound probes:

1. Scheme must be `https` (plain `http` is allowed **only** for literal
   loopback targets — local development convenience).
2. Host is validated as an IP literal or resolved once; **every** resolved
   address must be a public unicast address (loopback only for http-dev):
   IPv4/IPv6 loopback, RFC1918, link-local `169.254/16` (cloud metadata),
   CGNAT `100.64/10`, multicast, reserved, unspecified and IPv4-mapped IPv6
   forms are rejected (`PROBE_TARGET_BLOCKED`).
3. The probe client is constructed per probe with `redirect::Policy::none()`
   (no redirect following) and `resolve_to_addrs` pinning the validated
   addresses (DNS rebinding defence: the connection can only go to the
   validated set).
4. Response reads are capped at 64 KiB and the whole request at 10 s;
   response bodies are never reflected to users — only status classification
   (2xx/3xx = operational).

## Request hardening

- Body limit 64 KiB (all endpoints), request timeout 30 s, panic-catch layer.
- Rate limits: global 300 req/min/IP, `/auth/*` 20/min/IP, uptime checks
  10/min/IP; `X-Forwarded-For` honoured only when `AIDC_TRUST_PROXY=true`.
- Structured errors `{error, code?}` — no internals leaked; SQL states mapped
  to stable codes.
- Security headers on every response: `X-Content-Type-Options: nosniff`,
  `X-Frame-Options: DENY`, CSP with `frame-ancestors 'none'`,
  `Referrer-Policy: no-referrer`.
- Logging excludes query strings and cookies; secrets never logged.

## Data handling

- Console credentials (`aidcs_*`) are stored as SHA-256 hex + 18-char prefix;
  plaintext is returned exactly once at creation/rotation. Revocation is
  immediate; rotation keeps the previous secret valid for one hour (grace
  window) so deploys do not break.
- Branding logos are data-URL PNG/JPEG/WebP/SVG, ≤256 KB, magic-sniffed; SVG
  is rejected in the CSP sandbox (img-src allows data: but scripts cannot run).
- ACE client-secret envelopes are never decrypted or rewritten
  (`docs/blockers.md`).

## Residual risks / accepted trade-offs

- Process-local rate limiting (single instance on free tier).
- `rsa` crate Marvin advisory (RUSTSEC-2023-0071): accepted — JSON Web Key
  verification path only, no fix on the 0.9 line; documented in CI.
- Chrono is flagged unmaintained (RUSTSEC-2026-0543): accepted pending a
  community-consensus successor; contained behind `models.rs` timestamps.
