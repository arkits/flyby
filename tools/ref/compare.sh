#!/bin/sh
# Pixel-compare the Rust port against the original C code built by build.sh.
# usage: tools/ref/compare.sh SEED FRAMES [WxH] [STEP_MS]
set -e
cd "$(dirname "$0")/../.."
SEED=$1; FRAMES=$2; SIZE=${3:-640x480}; STEP=${4:-16}
W=${SIZE%x*}; H=${SIZE#*x}
TMP=${TMPDIR:-/tmp}/flyby2-compare.$$
mkdir -p "$TMP"
REF_SEED=$SEED REF_FRAMES=$FRAMES REF_W=$W REF_H=$H REF_STEP_MS=$STEP REF_OUT=$TMP/ref.ppm \
  tools/ref/build/flyby2_ref >/dev/null
target/release/flyby2 --layout lp64 --seed "$SEED" --frames "$FRAMES" --size "$SIZE" --step-ms "$STEP" \
  --dump "$TMP/rust.ppm" >/dev/null
printf 'seed=%s frames=%s size=%s step=%sms: ' "$SEED" "$FRAMES" "$SIZE" "$STEP"
python3 -I tools/ref/ppmdiff.py "$TMP/ref.ppm" "$TMP/rust.ppm" | head -4
STATUS=$?
rm -rf "$TMP"
exit $STATUS
