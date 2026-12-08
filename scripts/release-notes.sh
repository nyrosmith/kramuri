#!/usr/bin/env bash
# Prints the release notes of a version for `gh release create --notes-file`: the section of
# CHANGELOG.md as the English part and the one of CHANGELOG.de.md as the German part, with
# the language markers the update check reads (see docs/releasing.md). Fails when either
# section is missing or empty, so a release never goes out without both languages.
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=${1:?usage: scripts/release-notes.sh X.Y.Z}

section() {
    local text
    text=$(awk -v v="$VERSION" '
      /^## \[/ { if (found) exit; if (index($0, "## [" v "]") == 1) { found = 1; next } }
      found { print }
    ' "$1")
    if [[ -z "${text//[[:space:]]/}" ]]; then
        echo "no section for $VERSION in $1" >&2
        exit 1
    fi
    # Without leading and trailing blank lines.
    sed -e '/./,$!d' <<<"$text" | sed -e :a -e '/^\n*$/{$d;N;ba' -e '}'
}

EN=$(section CHANGELOG.md)
DE=$(section CHANGELOG.de.md)
printf '<!-- lang:en -->\n%s\n\n<!-- lang:de -->\n%s\n' "$EN" "$DE"
