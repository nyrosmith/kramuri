#!/usr/bin/env bash
# Renders README screenshots with a headless Chrome/Chromium against a running instance.
# Usage: scripts/screenshots.sh [base-url]   (default http://127.0.0.1:8080)
set -euo pipefail
BASE=${1:-http://127.0.0.1:8080}
OUT="$(dirname "$0")/../docs/screenshots"
mkdir -p "$OUT"
CHROME=$(command -v google-chrome || command -v chromium || command -v chromium-browser || true)
[[ -n "$CHROME" ]] || { echo "no headless Chrome/Chromium found" >&2; exit 1; }

shot() {
  "$CHROME" --headless=new --disable-gpu --hide-scrollbars --window-size="$3" \
    --virtual-time-budget=8000 --lang=en-US --screenshot="$OUT/$1.png" "$BASE$2" >/dev/null 2>&1
  echo "$OUT/$1.png"
}

shot overview "/" 1440,900
shot search "/?q=kat:laser" 1440,900
shot detail "/designs/${DETAIL_ID:-1}" 1440,1000
shot duplicates "/duplicates" 1440,1000
# docs/screenshots/programs.png is the "External programs" section cropped from a tall
# settings page (headless Chrome renders an empty page after scrolling to an anchor):
#   shot settings "/settings" 1440,6000, then crop the section (needs a local browser,
#   otherwise the section is read-only and shows no suggestions).
