#!/usr/bin/env bash
# Builds and starts Kramuri locally for manual testing.
#
# Usage: scripts/run-local.sh [--reset]
#   --reset   delete the local data directory first (fresh start)
#
# Environment (optional): KRAMURI_DATA_DIR (default ./data), KRAMURI_BIND
# (default 127.0.0.1:8090), KRAMURI_PASSWORD, KRAMURI_LOG.
set -euo pipefail
cd "$(dirname "$0")/.."

export KRAMURI_DATA_DIR=${KRAMURI_DATA_DIR:-./data}
export KRAMURI_BIND=${KRAMURI_BIND:-127.0.0.1:8090}

if [[ "${1:-}" == "--reset" ]]; then
  echo "Deleting $KRAMURI_DATA_DIR"
  rm -rf "$KRAMURI_DATA_DIR"
fi

echo "Building web UI …"
(cd web && { [[ -d node_modules ]] || npm ci; } && npm run build >/dev/null)

echo "Building server (release) …"
cargo build --release --quiet

echo "Kramuri on http://$KRAMURI_BIND (data: $KRAMURI_DATA_DIR) – stop with Ctrl+C"
exec target/release/kramuri
