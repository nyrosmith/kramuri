#!/usr/bin/env bash
# Builds the Windows package (kramuri.exe + example config + short guide) from Linux.
# Needs: mingw-w64 (sudo apt install mingw-w64), rustup target x86_64-pc-windows-gnu.
# Output: dist/kramuri-<version>-windows-x64.zip with a folder "Kramuri" inside. The folder
# name has no version, so an update is unpacked over the existing folder: shortcuts and
# paths stay valid, "data" is untouched (not in the zip), kramuri.toml is never shipped.
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
ZIP="dist/kramuri-$VERSION-windows-x64.zip"
STAGE="dist/windows"
OUT="$STAGE/Kramuri"

rustup target add x86_64-pc-windows-gnu >/dev/null
(cd web && { [[ -d node_modules ]] || npm ci; } && npm run build >/dev/null)
cargo build --release --target x86_64-pc-windows-gnu

rm -rf "$STAGE" "$ZIP"
mkdir -p "$OUT"
cp target/x86_64-pc-windows-gnu/release/kramuri.exe "$OUT/"
cp packaging/windows/kramuri.toml "$OUT/kramuri.toml.beispiel"
cp packaging/windows/LIESMICH.txt "$OUT/"
# Windows line endings for the text files (Notepad-friendly).
sed -i 's/$/\r/' "$OUT/LIESMICH.txt" "$OUT/kramuri.toml.beispiel"
(cd "$STAGE" && zip -qr "../$(basename "$ZIP")" Kramuri)
echo "$ZIP"
