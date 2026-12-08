#!/usr/bin/env bash
# Builds the Debian package for amd64 or arm64 (Debian 12+, Ubuntu 22.04+, Linux Mint 21+,
# Raspberry Pi OS 64 bit). Cross-builds with cargo-zigbuild against glibc 2.35 so the binary
# also runs on the oldest supported release, whatever the build machine has.
# Needs: zig (or `pip install ziglang`), cargo-zigbuild, cargo-deb, the built web UI.
# Output: dist/kramuri_<version>_<arch>.deb
set -euo pipefail
cd "$(dirname "$0")/.."

ARCH=${1:?usage: scripts/build-deb.sh amd64|arm64}
case "$ARCH" in
    amd64) TRIPLE=x86_64-unknown-linux-gnu ;;
    arm64) TRIPLE=aarch64-unknown-linux-gnu ;;
    *) echo "unknown architecture $ARCH" >&2; exit 2 ;;
esac
GLIBC=2.35

[[ -f web/dist/index.html ]] || (cd web && { [[ -d node_modules ]] || npm ci; } && npm run build >/dev/null)
rustup target add "$TRIPLE" >/dev/null
cargo zigbuild --release --locked --target "$TRIPLE.$GLIBC"
mkdir -p dist
# --no-strip: the release profile strips already (and the host strip cannot handle arm64).
cargo deb --no-build --no-strip --target "$TRIPLE" --output dist/
