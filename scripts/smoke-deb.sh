#!/usr/bin/env bash
# Installs a Kramuri .deb in the current (container) system and checks that it works:
# package installs with its dependencies, the binary starts, the web UI answers.
# Run as root inside a fresh Debian/Ubuntu container, e.g.
#   docker run --rm -v "$PWD":/src -w /src debian:13 scripts/smoke-deb.sh dist/kramuri_1.1.0_amd64.deb
set -euo pipefail

DEB=${1:?usage: scripts/smoke-deb.sh <package.deb>}
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq curl >/dev/null
apt-get install -y -qq "$(realpath "$DEB")"

kramuri --version
getent passwd kramuri >/dev/null || { echo "system user kramuri missing" >&2; exit 1; }
for f in /usr/lib/systemd/system/kramuri.service /usr/lib/systemd/user/kramuri.service \
    /etc/kramuri/kramuri.toml /usr/share/applications/kramuri.desktop; do
    [[ -f $f ]] || { echo "$f missing" >&2; exit 1; }
done

# Like the system service: as user kramuri with the packaged configuration.
DATA=$(mktemp -d)
chown kramuri: "$DATA"
setpriv --reuid=kramuri --regid=kramuri --init-groups env KRAMURI_PACKAGE=deb \
    KRAMURI_DATA_DIR="$DATA" KRAMURI_CONFIG=/etc/kramuri/kramuri.toml KRAMURI_UPDATE_CHECK=false \
    kramuri --port 18080 >"$DATA.log" 2>&1 &
PID=$!
for _ in $(seq 1 60); do
    if curl -fsS http://127.0.0.1:18080/api/info >"$DATA.info" 2>/dev/null; then break; fi
    sleep 0.5
done
kill "$PID" 2>/dev/null || true
if ! grep -q '"version"' "$DATA.info" 2>/dev/null; then
    echo "web UI did not answer; log:" >&2
    cat "$DATA.log" >&2
    exit 1
fi
cat "$DATA.info"; echo
apt-get remove -y -qq kramuri >/dev/null
echo "smoke test passed: $(basename "$DEB")"
