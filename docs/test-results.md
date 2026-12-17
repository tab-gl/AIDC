# Test results

Authoritative runs are GitHub Actions on PR #24 (Rust tooling is unavailable
in the authoring sandbox — every number below comes from a real CI run).

## Backend — `Backend` workflow (fmt · clippy · test · audit)

Run [50077599140](https://github.com/tab-gl/AIDC/actions/runs/50077599140)
(commit `99f9e76`, 2026-12-17): **all checks passed** in 2m04s.

| Gate | Result |
| --- | --- |
| `cargo fmt --check` | ✅ pass |
| `cargo clippy --all-targets --all-features -- -D warnings` | ✅ pass (zero warnings) |
| `cargo test --all-features` (real PostgreSQL 17 service container) | ✅ 46 tests passed, 0 failed |
| `cargo audit` | ✅ pass (2 advisories documented and ignored with justification: RUSTSEC-2026-0459 `libsqlite3-sys` — optional sqlx sqlite backend, never compiled in this postgres-only build; RUSTSEC-2023-0071 `rsa` Marvin — JWK verification path only, no 0.9.x fix. `chrono` unmaintained warning acknowledged) |

Test breakdown (`cargo test`):

| Suite | Tests | Result | Covers |
| --- | --- | --- | --- |
| lib unit tests | 23 | ✅ | config parsing, error mapping, redirect-URI/origin/scope validation, rate limiter, CSRF tokens, analytics classifier, uptime summaries, SSRF target validation |
| `migrations_test` | 3 | ✅ | idempotent re-apply, bookkeeping rows, schema shape vs. deployed database |
| `auth_session_test` | 5 | ✅ | `/api/me` contract, session cookie flags, logout idempotency, CSRF token + origin rejection, invalid JSON handling |
| `applications_test` | 3 | ✅ | full CRUD round-trip + quota/validation errors (INVALID_NAME, APPLICATION_LIMIT_REACHED, …) + redirect-URI rules |
| `tenancy_test` | 3 | ✅ | cross-tenant reads/writes return 404 across every application-scoped endpoint; global activity isolation |
| `monitoring_test` | 4 | ✅ | uptime summaries (no_data/operational/degraded), sessions filtering, SSRF rejection (loopback/private/link-local/mapped-IPv6) |
| `analytics_test` | 2 | ✅ | login bucketing + success/failure classification, operations sessions/uptime rollups |
| `provider_contract_test` | 3 | ✅ | live Ace ID discovery (PKCE S256, RS256, code flow), login redirect shape (state/nonce/challenge), forged-callback/transaction rejection |

## Frontend — `Validate frontend` workflow

- `frontend` job (typecheck + unit tests + production build): ✅ **pass** on
  every PR run — the frontend is unchanged.
- `browser` job (Playwright e2e): ⚠️ 2 failures in
  `e2e/console.spec.ts` ("phone shell floats the navigation…", "floating
  navigation fits the narrowest phone"). These fail **identically on `main`**
  (see run
  [49987650797](https://github.com/tab-gl/AIDC/actions/runs/49987650797),
  same assertions at `e2e/console.spec.ts:353`) — pre-existing phone-shell
  test issues, unrelated to the backend work.

## Iteration history

The suite was built and verified through 6 CI rounds (compile errors, axum 0.8
extractor semantics, concurrent-DDL race in test fixtures, one cross-tenant
activity leak caught by `tenancy_test`, one rate-limit burst mismatch caught by
`monitoring_test`). Failure digests were mirrored to PR #24 comments; each fix
is a separate commit on `arena/a1c63744-aidc`.
