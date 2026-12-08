#!/usr/bin/env bash
# Measures the idle memory (RSS) of Kramuri after a complete initialization of a
# synthetic library (≥ 1,000 files, mixed formats, nested folders).
#
# Usage: scripts/measure-memory.sh [path/to/kramuri] [file-count]
set -euo pipefail

BIN=${1:-target/release/kramuri}
COUNT=${2:-1200}
PORT=18199
WORK=$(mktemp -d)
trap 'kill "${PID:-0}" 2>/dev/null || true; rm -rf "$WORK"' EXIT

python3 "$(dirname "$0")/gen-test-library.py" "$WORK/lib" "$COUNT"

KRAMURI_DATA_DIR="$WORK/data" KRAMURI_BIND="127.0.0.1:$PORT" KRAMURI_RESCAN_INTERVAL_SECS=0 \
  KRAMURI_LOG=warn "$BIN" &
PID=$!

API="http://127.0.0.1:$PORT/api"
CSRF=(-H "Cookie: kramuri_csrf=measure" -H "X-CSRF-Token: measure")
until curl -sf "$API/info" >/dev/null; do sleep 0.2; done

START=$(date +%s)
curl -sf "${CSRF[@]}" -H 'Content-Type: application/json' \
  -d "{\"name\":\"test\",\"root_path\":\"$WORK/lib\"}" "$API/libraries" >/dev/null

# Wait until every library reports "ready" (inventory, hashing, previews done).
while true; do
  PHASES=$(curl -sf "$API/libraries" | python3 -c 'import json,sys; print(" ".join(l["init_phase"] for l in json.load(sys.stdin)))')
  [[ "$PHASES" =~ ^(ready ?)+$ ]] && break
  sleep 1
done
END=$(date +%s)

# Let the process settle, then read its memory.
sleep 20
RSS=$(awk '/VmRSS/ {print $2}' "/proc/$PID/status")
HWM=$(awk '/VmHWM/ {print $2}' "/proc/$PID/status")
DESIGNS=$(curl -sf "$API/catalog" | python3 -c 'import json,sys; print(json.load(sys.stdin)["total"])')

echo "files:            $COUNT"
echo "designs:          $DESIGNS"
echo "initialization:   $((END - START)) s"
echo "idle RSS:         $((RSS / 1024)) MiB"
echo "peak RSS (server): $((HWM / 1024)) MiB"
