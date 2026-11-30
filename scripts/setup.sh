#!/usr/bin/env bash
# One-time setup for local development (macOS / Linux).
#
#   bash scripts/setup.sh
#
# Creates backend/.env from the example if it does not exist yet, and the
# folder local emails are written to. Safe to re-run: it never overwrites an
# existing .env. The Docker images bring Tectonic, Postgres and the bucket.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"

if [ -f "$ROOT/backend/.env" ]; then
  echo "keep    backend/.env (already exists)"
else
  cp "$ROOT/backend/.env.example" "$ROOT/backend/.env"
  echo "created backend/.env"
fi
mkdir -p "$ROOT/backend/.outbox"

cat <<'NEXT'

Next:
  1. Put your Anthropic key in backend/.env as ANTHROPIC_API_KEY
     (and optionally TAVILY_API_KEY for company research).
  2. just up        (or: docker compose up -d)
  3. just seed you@example.com "a long enough password"
  4. Open http://localhost:5190
NEXT
