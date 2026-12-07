#!/bin/sh
# Regenerate tests/golden_frames.txt from the ORIGINAL C code (tools/ref/build).
#   ss  seed frames WxH step_ms fnv1a64                      (screensaver)
#   app seed frames WxH step_ms smoke keys timescale fnv1a64 (standalone app)
# smoke is the INF smoke line (RIBBONSMOKE as shipped, or SOLIDSMOKE, ...,
# or DEFAULT for none); keys/timescale use "-" for none.
set -e
cd "$(dirname "$0")/../.."
ROOT=$PWD
TMP=${TMPDIR:-/tmp}/flyby2-golden.$$
mkdir -p "$TMP"
OUT=tests/golden_frames.txt
hash() {
  python3 -I -c "
import sys
d=open(sys.argv[1],'rb').read().split(b'\n',3)[3]
h=0xcbf29ce484222325
for b in d:
    h^=b; h=(h*0x100000001b3)&0xffffffffffffffff
print('%016x'%h)" "$1"
}
datadir() { # $1 = smoke line
  D=$TMP/data-$1
  if [ ! -d "$D" ]; then
    mkdir -p "$D"
    for f in FLYBY2/binary/*.SRF FLYBY2/binary/*.PC2 FLYBY2/binary/*.TER FLYBY2/binary/*.FLD; do ln -s "$ROOT/$f" "$D/"; done
    if [ "$1" = DEFAULT ]; then grep -v SMOKE FLYBY2/binary/FLYBY.INF > "$D/FLYBY.INF"
    else sed "s/RIBBONSMOKE/$1/" FLYBY2/binary/FLYBY.INF > "$D/FLYBY.INF"; fi
  fi
  echo "$D"
}
{
echo "# Frames rendered by the original FLYBY2 C code (tools/ref, x86-64), x64 MSVC scratch layout."
echo "# ss  seed frames size step_ms fnv1a64"
echo "# app seed frames size step_ms smoke keys timescale fnv1a64"
while read -r seed frames size step; do
  W=${size%x*}; H=${size#*x}
  REF_SEED=$seed REF_FRAMES=$frames REF_W=$W REF_H=$H REF_STEP_MS=$step REF_OUT=$TMP/f.ppm \
    tools/ref/build/flyby2_ref >/dev/null
  echo "ss $seed $frames $size $step $(hash $TMP/f.ppm)"
done <<LIST
1 1 640x480 16
1 60 640x480 16
1 400 640x480 16
2 150 640x480 16
5 1111 640x480 16
7 2500 640x480 16
3 1500 1280x720 16
21 4000 320x200 33
77 150 333x777 50
1234 1500 800x600 3
9 3500 640x480 2
16 4000 640x480 2
LIST
while read -r seed frames size step smoke keys ts; do
  W=${size%x*}; H=${size#*x}
  D=$(datadir $smoke)
  K=$keys; [ "$K" = - ] && K=""
  T=$ts; [ "$T" = - ] && T=""
  (cd "$D" && REF_SEED=$seed REF_FRAMES=$frames REF_W=$W REF_H=$H REF_STEP_MS=$step REF_KEYS=$K \
    REF_TIMESCALE=$T REF_OUT=$TMP/a.ppm "$ROOT/tools/ref/build/flyby2_app_ref" >/dev/null)
  echo "app $seed $frames $size $step $smoke $keys $ts $(hash $TMP/a.ppm)"
done <<LIST
1 100 640x480 16 RIBBONSMOKE - -
1 2000 640x480 16 RIBBONSMOKE - -
3 1500 640x480 25 RIBBONSMOKE 10:84,20:65,30:66,400:84 -
6 900 640x480 7 RIBBONSMOKE 100:84,100:88 1.7
13 3000 640x480 3 RIBBONSMOKE - -
2 3000 1024x768 5 RIBBONSMOKE - -
4 1200 640x480 16 SOLIDSMOKE - -
9 2500 800x600 7 SOLIDSMOKE - -
4 1200 640x480 16 WIRESMOKE - -
21 900 320x240 33 TRAILSMOKE - -
9 2500 800x600 7 DEFAULT - 2.5
LIST
} > $OUT
rm -rf "$TMP"
cat $OUT
