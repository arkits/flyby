#!/bin/sh
# Regenerate tests/golden_frames.txt from the ORIGINAL C code (tools/ref/build).
# Each line: seed frames WxH step_ms fnv1a64(rgb bytes of the captured frame)
set -e
cd "$(dirname "$0")/../.."
TMP=${TMPDIR:-/tmp}/flyby2-golden.$$
mkdir -p "$TMP"
OUT=tests/golden_frames.txt
echo "# Frames rendered by the original FLYBY2 C code (tools/ref), x64 MSVC scratch layout (the shipped build)." > $OUT
echo "# seed frames size step_ms fnv1a64" >> $OUT
while read -r seed frames size step; do
  W=${size%x*}; H=${size#*x}
  REF_SEED=$seed REF_FRAMES=$frames REF_W=$W REF_H=$H REF_STEP_MS=$step REF_OUT=$TMP/f.ppm \
    tools/ref/build/flyby2_ref >/dev/null
  h=$(python3 -I -c "
import sys
d=open(sys.argv[1],'rb').read().split(b'\n',3)[3]
h=0xcbf29ce484222325
for b in d:
    h^=b; h=(h*0x100000001b3)&0xffffffffffffffff
print('%016x'%h)" $TMP/f.ppm)
  echo "$seed $frames $size $step $h" >> $OUT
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
rm -rf "$TMP"
cat $OUT
