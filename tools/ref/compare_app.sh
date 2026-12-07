#!/bin/sh
# Pixel-compare the standalone app (FLYBY2.exe) port against the original.
# usage: tools/ref/compare_app.sh SEED FRAMES [WxH] [STEP_MS] [KEYS] [DATA_DIR] [TIMESCALE]
#   KEYS      "F:VK,F:VK" key presses after F frames (e.g. "50:65" = 'A')
#   DATA_DIR  directory with flyby.inf and data (default FLYBY2/binary)
set -e
cd "$(dirname "$0")/../.."
SEED=$1; FRAMES=$2; SIZE=${3:-640x480}; STEP=${4:-16}; KEYS=${5:-}; DATA=${6:-FLYBY2/binary}; TS=${7:-}
W=${SIZE%x*}; H=${SIZE#*x}
ROOT=$PWD
TMP=${TMPDIR:-/tmp}/flyby2-compare-app.$$
mkdir -p "$TMP"
(cd "$DATA" && REF_SEED=$SEED REF_FRAMES=$FRAMES REF_W=$W REF_H=$H REF_STEP_MS=$STEP REF_KEYS=$KEYS \
  REF_TIMESCALE=$TS REF_OUT=$TMP/ref.ppm "$ROOT/tools/ref/build/flyby2_app_ref" >/dev/null)
EXTRA=""
[ -n "$TS" ] && EXTRA="--timescale $TS"
target/release/flyby2 --app standalone --data "$DATA" --seed "$SEED" --frames "$FRAMES" --size "$SIZE" \
  --step-ms "$STEP" --keys "$KEYS" $EXTRA --dump "$TMP/rust.ppm" >/dev/null
printf 'app seed=%s frames=%s size=%s step=%sms keys=%s data=%s ts=%s: ' "$SEED" "$FRAMES" "$SIZE" "$STEP" "$KEYS" "$(basename $DATA)" "$TS"
python3 -I tools/ref/ppmdiff.py "$TMP/ref.ppm" "$TMP/rust.ppm" | head -4
rm -rf "$TMP"
