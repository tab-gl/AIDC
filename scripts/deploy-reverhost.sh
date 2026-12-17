#!/usr/bin/env bash
# Deploy the AIDC backend to Reverhost (https://reverhost.com).
#
# Prerequisites (one-time, on your machine):
#   1. Install the Reverhost CLI:  curl -fsSL https://reverhost.com/install.sh | sh
#      (fallback: `npx -y ezhst` — deprecated npm wrapper, same commands)
#   2. Log in:  rever login          (or `rever register --name --email --password`
#      and `rever verify <code>`)
#   3. Fill in backend/.env.production with the values from
#      docs/environment-variables.md (the file is gitignored; secrets never
#      enter the repository or the image).
#
# Usage:
#   scripts/deploy-reverhost.sh                 # deploy backend/ to project "aidc"
#   REVER_PROJECT=my-proj scripts/deploy-reverhost.sh
#   REVER_DOMAIN=api.console.ace-base.cc scripts/deploy-reverhost.sh   # custom domain
set -euo pipefail
cd "$(dirname "$0")/.."

PROJECT="${REVER_PROJECT:-aidc}"
APP="${REVER_APP:-aidc-backend}"
ENV_FILE="${REVER_ENV_FILE:-backend/.env.production}"

# ---- CLI discovery -------------------------------------------------------
CLI="${REVER_CLI:-}"
if [ -z "$CLI" ]; then
  if command -v rever >/dev/null 2>&1; then CLI=rever
  elif command -v ezhst >/dev/null 2>&1; then CLI=ezhst
  else
    echo "error: Reverhost CLI not found." >&2
    echo "  install: curl -fsSL https://reverhost.com/install.sh | sh" >&2
    echo "  (or set REVER_CLI to the binary)" >&2
    exit 1
  fi
fi
echo "==> using CLI: $CLI"
"$CLI" whoami

# ---- env file checklist --------------------------------------------------
if [ ! -f "$ENV_FILE" ]; then
  echo "error: $ENV_FILE is missing." >&2
  echo "  Copy backend/.env.example to backend/.env.production and fill in:" >&2
  echo "    AIDC_DATABASE_URL   (Supabase pooled connection string)" >&2
  echo "    AIDC_PUBLIC_ORIGIN  (https://console.ace-base.cc)" >&2
  echo "    AIDC_OIDC_CLIENT_ID (aid-console)" >&2
  echo "    AIDC_SESSION_SECRET (openssl rand -base64 48)" >&2
  echo "    AIDC_TRUST_PROXY=true, AIDC_COOKIE_SECURE=true" >&2
  exit 1
fi
missing=""
for key in AIDC_DATABASE_URL AIDC_PUBLIC_ORIGIN AIDC_OIDC_CLIENT_ID AIDC_SESSION_SECRET; do
  grep -q "^${key}=" "$ENV_FILE" || missing="$missing $key"
done
if [ -n "$missing" ]; then
  echo "error: $ENV_FILE is missing required keys:$missing" >&2
  exit 1
fi
echo "==> env file $ENV_FILE passes the checklist (values are never printed)"

# ---- project, build settings, env, deploy --------------------------------
echo "==> project $PROJECT (app $APP)"
"$CLI" projects create "$PROJECT" --json 2>/dev/null || true
"$CLI" link --project "$PROJECT" --app "$APP" --json 2>/dev/null || \
  "$CLI" link --project "$PROJECT" 2>/dev/null || true

echo "==> build settings: Dockerfile at backend/ root of the upload"
cd backend
"$CLI" build set --root-dir "" 2>/dev/null || true
"$CLI" build dockerfile set -f Dockerfile

echo "==> importing environment (applied on this deploy)"
"$CLI" env import "../$ENV_FILE"

echo "==> deploying (upload, build image, start)"
"$CLI" deploy --json

if [ -n "${REVER_DOMAIN:-}" ]; then
  echo "==> custom domain $REVER_DOMAIN"
  "$CLI" domains add "$REVER_DOMAIN" || true
  echo "    Set the DNS record the CLI printed, then run: $CLI domains verify $REVER_DOMAIN"
fi

echo "==> done. Smoke-check when DNS/TLS is live:"
echo "    curl -fsS https://<your-app-host>/healthz"
echo "    curl -fsS https://<your-app-host>/readyz"
