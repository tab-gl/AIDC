#!/usr/bin/env bash
# Run the backend suite against a disposable PostgreSQL, then frontend checks.
set -euo pipefail
cd "$(dirname "$0")/.."

DB_URL="${AIDC_TEST_DATABASE_URL:-}"
if [ -z "$DB_URL" ]; then
  if command -v docker >/dev/null 2>&1; then
    echo "==> starting disposable PostgreSQL for tests"
    docker rm -f aidc-test-postgres 2>/dev/null || true
    docker run --rm -d --name aidc-test-postgres -p 5433:5432 \
      -e POSTGRES_PASSWORD=aidc -e POSTGRES_DB=aidc_test postgres:17
    for _ in $(seq 1 30); do
      docker exec aidc-test-postgres pg_isready -U aidc >/dev/null 2>&1 && break
      sleep 1
    done
    export AIDC_TEST_DATABASE_URL="postgres://aidc:aidc@127.0.0.1:5433/aidc_test"
  else
    echo "error: set AIDC_TEST_DATABASE_URL (or install Docker)" >&2
    exit 1
  fi
fi

echo "==> cargo test"
(cd backend && cargo fmt --check && cargo clippy --all-targets --all-features -- -D warnings && cargo test --all-features)

echo "==> frontend check + tests + build"
npm ci --silent
npm run check
npm test
npm run build

echo "==> all local checks passed (Playwright e2e: npm run test:e2e)"
