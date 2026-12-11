#!/bin/sh
# Prepares the tools container, then runs the command: installs the npm dependencies on first
# use (into a named volume), builds a Linux bzclient, and points the runner at Toxiproxy.
set -e
cd /repo
if [ ! -d node_modules/express ]; then npm ci --no-audit --no-fund; fi
cargo build -p bzclient
export BZCLIENT_BIN="${CARGO_TARGET_DIR}/debug/bzclient"
export E2E_TOXIPROXY_API="${E2E_TOXIPROXY_API:-http://toxiproxy:8474}"
export E2E_PROXY_UPSTREAM_HOST="${E2E_PROXY_UPSTREAM_HOST:-$(hostname -i | cut -d" " -f1)}"
export E2E_PROXY_CLIENT_HOST="${E2E_PROXY_CLIENT_HOST:-toxiproxy}"
# Not exec: after the command, hand what it wrote into the bind-mounted repo back to the host user
# (E2E_UID / E2E_GID, set by e2e/run-docker), so a Linux host is not left with root-owned files.
rc=0
"$@" || rc=$?
if [ -n "${E2E_UID:-}" ]; then
  chown -R "$E2E_UID:${E2E_GID:-$E2E_UID}" /repo/target/tmp /repo/target/e2e-shapes /repo/e2e/request-shapes/tests/snapshots /repo/e2e/fixtures/official 2>/dev/null || true
fi
exit $rc
