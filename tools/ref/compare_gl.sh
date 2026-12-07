#!/bin/sh
# Compare the FLYBY2GL.exe port against the original drawing through macOS's
# software OpenGL (tools/ref/build/flyby2_gl_ref).  Polygons are expected to
# match exactly; line rasterization is implementation-defined in OpenGL, so a
# small number of line pixels may differ.
# usage: tools/ref/compare_gl.sh SEED FRAMES [WxH] [STEP_MS] [KEYS]
set -e
cd "$(dirname "$0")/../.."
SEED=$1; FRAMES=$2; SIZE=${3:-640x480}; STEP=${4:-16}; KEYS=${5:-}
W=${SIZE%x*}; H=${SIZE#*x}
ROOT=$PWD
TMP=${TMPDIR:-/tmp}/flyby2-compare-gl.$$
mkdir -p "$TMP"
(cd FLYBY2/binary && REF_SEED=$SEED REF_FRAMES=$FRAMES REF_W=$W REF_H=$H REF_STEP_MS=$STEP REF_KEYS=$KEYS \
  REF_OUT=$TMP/ref.ppm "$ROOT/tools/ref/build/flyby2_gl_ref" >/dev/null)
target/release/flyby2 --app standalone-gl --seed "$SEED" --frames "$FRAMES" --size "$SIZE" --step-ms "$STEP" \
  --keys "$KEYS" --dump "$TMP/rust.ppm" >/dev/null 2>&1
printf 'gl seed=%s frames=%s size=%s step=%sms: ' "$SEED" "$FRAMES" "$SIZE" "$STEP"
python3 -I tools/ref/ppmdiff.py "$TMP/ref.ppm" "$TMP/rust.ppm" | head -1
rm -rf "$TMP"
