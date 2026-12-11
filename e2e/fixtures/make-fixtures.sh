#!/bin/bash
# Regenerate e2e/fixtures/official/*.json from the mitmproxy captures under captures/ (git-excluded).
# Each file is the request SHAPES of one capture (see shape.py); nothing else is kept. Then run
# `node e2e/fixtures/check-secrets.ts` before committing.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
OUT="$ROOT/e2e/fixtures/official"
mkdir -p "$OUT"
# mitmproxy 12.3.1 from the host if it is installed, else from its pinned Docker image (read-only repo mount).
run() { # name flows-file
  echo "== $1"
  if command -v mitmdump >/dev/null 2>&1; then
    CAPTURE="$1" SHAPES_OUT="$OUT/$1.json" mitmdump -nq -r "$2" -s "$ROOT/e2e/fixtures/shape.py"
  else
    rel="${2#$ROOT/}"
    docker run --rm -v "$ROOT/captures:/repo/captures:ro" -v "$ROOT/e2e/fixtures:/repo/e2e/fixtures" \
      -e CAPTURE="$1" -e SHAPES_OUT="/repo/e2e/fixtures/official/$1.json" \
      --entrypoint mitmdump mitmproxy/mitmproxy:12.3.1 -nq -r "/repo/$rel" -s /repo/e2e/fixtures/shape.py
  fi
}
run wine-20261210 "$ROOT/captures/wine-20261210/flows-20261210-233013.mitm"
run wine-machine2 "$ROOT/captures/wine-machine2/flows-20261211-062258.mitm"
run wine-machine3 "$ROOT/captures/wine-machine3/flows-20261211-110926.mitm"
run wine3 "$ROOT/captures/wine3/flows-restore-20261211.mitm"
node "$ROOT/e2e/fixtures/check-secrets.ts"  # needs Node 24 (or: docker compose -f e2e/docker-compose.yml run --rm tools node e2e/fixtures/check-secrets.ts)
