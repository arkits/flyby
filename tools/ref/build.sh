#!/bin/sh
# Build the reference binary from the ORIGINAL C sources in ../../FLYBY2.
set -e
cd "$(dirname "$0")"
O=../../FLYBY2
OUT=${OUT:-build}
mkdir -p "$OUT"
CF="-include include/ref_prelude.h -std=gnu89 -O1 -w -fno-fast-math -ffp-contract=off -Iinclude -I$O/impulse/src -I$O/aurora/src -I$O/skyhawk/SRC"
IMP=$(ls $O/impulse/src/*.c)
SRCS="$IMP $O/impulse/src/winscsv/iwinscsv.c $O/impulse/src/winscsv/iwildcat.c $O/impulse/src/winscsv/iwcpolyg.c \
  $O/impulse/src/winscsv/iwccolor.c $O/aurora/src/aurora.c $O/aurora/src/asmoke.c $O/aurora/src/ashare.c \
  $O/aurora/src/afldfile.c $O/aurora/src/adyna.c $O/aurora/src/adynaf.c $O/skyhawk/SRC/args.c $O/skyhawk/SRC/exprintf.c $O/skyhawk/SRC/string.c \
  $O/skyhawk/SRC/filename.c $O/flyby2_s/data.c ref_win32.c"
# sin/cos/tan/atan from the same `libm` crate the Rust port uses.
cargo build --release --quiet --manifest-path mathlib/Cargo.toml --target-dir "$OUT/mathlib"
MATHLIB="$OUT/mathlib/release/libflyby2_ref_mathlib.a"
cc $CF -Dclock=ref_clock -Drand=ms_rand -Dsrand=ms_srand -fno-builtin -c $O/flyby2_s/flyby2_s.c -o $OUT/flyby2_s.o
cc $CF -fno-builtin $SRCS $OUT/flyby2_s.o "$MATHLIB" -o $OUT/flyby2_ref
echo "built $OUT/flyby2_ref"
