# Known blockers and documented limitations

## 1. ACE client-secret envelope (`aceid_clients.client_secret`)

**What:** The Ace ID identity schema stores registered-client secrets as an
encrypted envelope: a JSON document
`{v:"1", alg:"aes-256-gcm", ct, iv, aad}`. The key derivation and AAD
semantics live in the private Ace ID service repository (not in the public
`aid-sdk`), so this backend cannot reproduce the encryption.

**Impact:** The console's own credentials (`application_credentials`,
`aidcs_`-prefixed, SHA-256-hashed) are fully functional — list, rotate
(two-window grace), revoke. But *rotating the ACE registered-client secret*
of an application is **record-only**: the new secret is shown to the developer
and stored per the `AIDC_CLIENT_SECRET_SYNC` policy, while the IdP envelope
remains untouched. Public clients (`token_endpoint_auth_method=none`, PKCE)
are unaffected — they have no secret.

**Status:** Isolated behind `applications::client_registry` with the
`ClientSecretSync` adapter; `record_only` (default) is the only safe setting in
production. Unblocked when Ace ID publishes the envelope scheme or an SDK
function to update `aceid_clients.client_secret` — the call site is a single
function.

## 2. `aceid_auth_events` vocabulary

**What:** The audit-feed and analytics classification infer success/failure
from `event_type` machine ids (`login.success`, `token.invalid_grant`, …) and
`metadata.success`, because the shared identity schema documents no fixed
enumeration. Verified data used `login.success` / `login.failed`, plus
`mfa.enrolled` and `credential.rotated` as activity labels.

**Impact:** Event types outside the known families are rendered with the
fallback humaniser and counted as operations, not sign-ins. The classifier is
centralised in `analytics/mod.rs` and covered by tests.

## 3. Session sharing semantics

**What:** The deployed console treats Ace ID sessions as IdP-owned and logs
out by clearing console cookies; the SDK offers `end_session` (RP-initiated
logout). This backend implements console-side logout (cookie clearing +
console-session revocation + CSRF cookie clearing) and does not call
`end_session`, matching the observed frontend flow. It can be enabled later
without contract changes.

## 4. Local Rust toolchain in the authoring sandbox

The Arena development sandbox cannot reach crates.io/rustup; all Rust
verification runs on GitHub Actions (`backend.yml`), which also auto-commits
`cargo fmt` output and the generated `Cargo.lock`. The Actions log host is
unreachable from the sandbox, so job output is mirrored into PR comments and
workflow artifacts.

## 5. Supabase free-tier deploy caveat

Free Supabase projects have no database branching/cloning and only 1-day logs;
production deploys need either a short maintenance window (migrations are
idempotent) or a shadow database. The project pauses after 7 days of DB
inactivity — see `docs/runbook.md`.
