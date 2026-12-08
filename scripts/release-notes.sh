#!/usr/bin/env bash
# Prints release notes for `gh release create --notes-file`: the CHANGELOG section of the
# given version as the English part and an empty German part to fill in (see docs/releasing.md).
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=${1:?usage: scripts/release-notes.sh X.Y.Z}
SECTION=$(awk -v v="$VERSION" '
  /^## \[/ { if (found) exit; if (index($0, "## [" v "]") == 1) { found = 1; next } }
  found { print }
' CHANGELOG.md)
[[ -n "${SECTION//[[:space:]]/}" ]] || { echo "no CHANGELOG section for $VERSION" >&2; exit 1; }

printf '<!-- lang:en -->\n%s\n\n<!-- lang:de -->\n### Neu\n- TODO\n' "$(sed -e '/./,$!d' <<<"$SECTION" | sed -e :a -e '/^\n*$/{$d;N;ba' -e '}')"
