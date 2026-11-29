#!/usr/bin/env bash
# Builds every plugin library the Windows app loads into dist/ladspa, from the
# original sources: the BigLinux Rust plugins (speech-enhancement-native) and
# the SWH C plugins (swh-plugins 0.4.17), plus the GTCRN-AEC model.
# Needs: rustup target x86_64-pc-windows-gnu, mingw-w64-gcc, perl XML::Parser.
set -euo pipefail
HERE="$(cd "$(dirname "$0")/.." && pwd)"
SEN="$HERE/vendor/speech-enhancement-native"
SWH="$HERE/vendor/swh-plugins"
T=x86_64-pc-windows-gnu
CC=x86_64-w64-mingw32-gcc
OUT="$HERE/dist/ladspa"
"$HERE/tools/apply-patches.sh"
mkdir -p "$OUT" "$HERE/dist/models"

echo "== BigLinux Rust plugins"
(cd "$SEN" && cargo build --release --locked --target $T -p dfn3-ladspa -p dfn3ll-ladspa -p limiter-ladspa)
(cd "$SEN" && cargo build --locked --profile release-unwind --target $T -p dpdfnet-native)
cp "$SEN"/target/$T/release/{dfn3_ladspa,dfn3ll_ladspa,limiter_ladspa}.dll "$OUT/"
cp "$SEN"/target/$T/release-unwind/dpdfnet_native.dll "$OUT/"
cp "$SEN"/gtcrn-aec/model/localvqe-pi-aec-v1-49k-f32.gguf "$HERE/dist/models/"
# DPDFNet reads its weights at run time (DPDFNET_NATIVE_MODEL); the app points it here.
rm -rf "$HERE/dist/models/dpdfnet2_48khz_hr-w8a16"
cp -r "$SEN"/dpdfnet/model/dpdfnet2_48khz_hr-w8a16 "$HERE/dist/models/"

echo "== SWH plugins (original C, WIN32 build path)"
(cd "$HERE" && cargo build --release --target $T -p fftw-shim)
SHIM="$HERE/target/$T/release/libfftw_shim.a"
BUILD="$HERE/target/swh-win"
mkdir -p "$BUILD"
CFLAGS=(-O2 -DWIN32 -I"$HERE/native/swh/inc" -I"$HERE/native/swh" -I"$HERE/crates/fftw-shim/include" -I"$SWH")
for p in gate_1410 sc4m_1916 amp_1181 pitch_scale_1193; do
  (cd "$SWH" && perl makestub.pl $p.xml > "$BUILD/$p.c")
  extra=()
  [[ $p == pitch_scale_1193 ]] && extra=("$SWH/util/pitchscale.c" "$SHIM" -lws2_32 -lbcrypt -luserenv -lntdll -lsynchronization)
  [[ $p == sc4m_1916 ]] && extra=("$SWH/util/db.c" "$SWH/util/rms.c")
  # Under WIN32 the generated C marks ladspa_descriptor __declspec(dllexport),
  # so the linker exports that symbol only.
  $CC "${CFLAGS[@]}" -shared -static-libgcc "$BUILD/$p.c" "${extra[@]}" -lm -o "$OUT/$p.dll"
done
ls -la "$OUT"
