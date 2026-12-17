#!/usr/bin/env bash
# Local development: backend on :3000 (the Vite dev server proxies /api and
# /auth there) with migrations applied on startup.
set -euo pipefail
cd "$(dirname "$0")/.."

if [ ! -f backend/.env ]; then
  echo "Copy backend/.env.example to backend/.env and adjust it first." >&2
  exit 1
fi

# Start a disposable PostgreSQL if none is reachable and Docker exists.
if ! (exec 3<>/dev/tcp/127.0.0.1/5432) 2>/dev/null; then
  if command -v docker >/dev/null 2>&1; then
    echo "==> starting disposable PostgreSQL on :5432"
    docker rm -f aidc-dev-postgres 2>/dev/null || true
    docker run --rm -d --name aidc-dev-postgres -p 5432:5432 \
      -e POSTGRES_PASSWORD=aidc -e POSTGRES_DB=aidc_dev postgres:17
    sleep 3
  else
    echo "warning: no PostgreSQL on :5432 and no Docker; set AIDC_DATABASE_URL" >&2
  fi
fi

echo "==> backend on http://127.0.0.1:3000 (frontend: npm run dev)"
cd backend
set -a; . ../backend/.env; set +a
exec cargo run
