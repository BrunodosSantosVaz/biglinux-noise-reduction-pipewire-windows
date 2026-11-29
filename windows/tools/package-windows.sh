#!/usr/bin/env bash
# Builds the app and the APO for Windows and wraps dist/ (from build-windows.sh) into the
# NSIS installer dist/FiltrarRuidos-<version>-setup.exe.
set -euo pipefail
HERE="$(cd "$(dirname "$0")/.." && pwd)"
TARGET=x86_64-pc-windows-gnu
VERSION="$(cat "$HERE/VERSION")"
cd "$HERE"
cargo build --release --target "$TARGET" -p bl-app -p bl-apo
command cp -f "target/$TARGET/release/filtrar-ruidos.exe" "target/$TARGET/release/filtrar_ruidos_apo.dll" dist/
sed 's/$/\r/' ../LICENSE > dist/LICENSE.txt
OUT="$HERE/dist/FiltrarRuidos-$VERSION-setup.exe"
makensis -V2 -DVERSION="$VERSION" -DDIST="$HERE/dist" -DOUT="$OUT" installer/filtrar-ruidos.nsi
ls -la "$OUT"
