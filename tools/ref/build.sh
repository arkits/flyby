#!/bin/sh
# Build the reference binaries from the ORIGINAL C sources in ../../FLYBY2.
#
# They are built for x86-64 (run under Rosetta on Apple silicon) because the
# shipped binaries are x64: conversions such as (int)NaN must give 0x80000000
# as on x64, not 0 as on ARM.  -fwrapv mirrors MSVC's wrapping integer
# arithmetic.
set -e
cd "$(dirname "$0")"
O=../../FLYBY2
OUT=${OUT:-build}
mkdir -p "$OUT"
CF="-arch x86_64 -fwrapv -include include/ref_prelude.h -std=gnu89 -O1 -w -fno-fast-math -ffp-contract=off -Iinclude -I$O/impulse/src -I$O/aurora/src -I$O/skyhawk/SRC"
IMP=$(ls $O/impulse/src/*.c)
SRCS="$IMP $O/impulse/src/winscsv/iwinscsv.c $O/impulse/src/winscsv/iwildcat.c $O/impulse/src/winscsv/iwcpolyg.c \
  $O/impulse/src/winscsv/iwccolor.c $O/aurora/src/aurora.c $O/aurora/src/asmoke.c $O/aurora/src/ashare.c \
  $O/aurora/src/afldfile.c $O/aurora/src/adyna.c $O/aurora/src/adynaf.c $O/skyhawk/SRC/args.c $O/skyhawk/SRC/exprintf.c $O/skyhawk/SRC/string.c \
  $O/skyhawk/SRC/filename.c $O/flyby2_s/data.c ref_win32.c ref_scsv.c"
# sin/cos/tan/atan from the same `libm` crate the Rust port uses.
cargo build --release --quiet --manifest-path mathlib/Cargo.toml --target-dir "$OUT/mathlib" --target x86_64-apple-darwin
MATHLIB="$OUT/mathlib/x86_64-apple-darwin/release/libflyby2_ref_mathlib.a"
cc $CF -Dclock=ref_clock -Drand=ms_rand -Dsrand=ms_srand -fno-builtin -c $O/flyby2_s/flyby2_s.c -o $OUT/flyby2_s.o
cc $CF -fno-builtin $SRCS $OUT/flyby2_s.o "$MATHLIB" -o $OUT/flyby2_ref
echo "built $OUT/flyby2_ref"

# Standalone app: flyby2/FLYBY.C + ASMOKE.C on the win32dib back end.
APPSRCS="$IMP $O/impulse/src/win32dib/iwin95di.c $O/impulse/src/win32dib/iwinapi.c \
  $O/impulse/src/win32dib/iwildcat.c $O/impulse/src/win32dib/iwcpolyg.c $O/impulse/src/win32dib/iwccolor.c \
  $O/skyhawk/SRC/args.c $O/skyhawk/SRC/exprintf.c $O/skyhawk/SRC/string.c $O/skyhawk/SRC/filename.c \
  ref_win32.c ref_app.c"
cc $CF -Dclock=ref_clock -Drand=ms_rand -Dsrand=ms_srand -Dmain=flyby_main -fno-builtin \
  -I$O/flyby2 -x c -c $O/flyby2/FLYBY.C -o $OUT/FLYBY.o
cc $CF -fno-builtin -I$O/flyby2 -x c -c $O/flyby2/ASMOKE.C -o $OUT/ASMOKE.o
cc $CF -fno-builtin -I$O/flyby2 $APPSRCS $OUT/FLYBY.o $OUT/ASMOKE.o "$MATHLIB" -o $OUT/flyby2_app_ref
echo "built $OUT/flyby2_app_ref"

# Standalone OpenGL app (FLYBY2GL.exe): same program, win32ogl back end
# (iopengl.c, without BIACCEL3D as in the CMake build) on macOS OpenGL.
GLSRCS="$IMP $O/impulse/src/win32ogl/iopengl.c $O/impulse/src/win32ogl/iwinapi.c \
  $O/skyhawk/SRC/args.c $O/skyhawk/SRC/exprintf.c $O/skyhawk/SRC/string.c $O/skyhawk/SRC/filename.c \
  ref_win32.c ref_app.c ref_gl.c"
cc $CF -DGL_SILENCE_DEPRECATION -fno-builtin -I$O/impulse/src/win32ogl $GLSRCS $OUT/FLYBY.o $OUT/ASMOKE.o \
  "$MATHLIB" -framework OpenGL -o $OUT/flyby2_gl_ref
echo "built $OUT/flyby2_gl_ref"
