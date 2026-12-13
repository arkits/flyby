#!/bin/sh
# Build the browser version into web/pkg (and, with a nightly toolchain,
# the threaded build into web/pkg-mt).  Serve web/ statically; the threaded
# build is used only on cross-origin-isolated pages (scripts/serve-web.py
# sends the COOP/COEP headers).
# Needs the wasm-bindgen CLI matching the crate version:
#   cargo install wasm-bindgen-cli --version 0.2.130 --locked
set -e
cd "$(dirname "$0")/.."
rustup target add wasm32-unknown-unknown >/dev/null 2>&1 || true

# SIMD (wasm simd128; every current browser): LLVM auto-vectorises without
# reassociating floats, so frames stay bit-identical to the scalar build.
RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+simd128" \
  cargo rustc --lib --release --target wasm32-unknown-unknown --crate-type cdylib --no-default-features
# Use wasm-bindgen from PATH, else fetch the prebuilt release matching the
# crate version (Linux CI such as Vercel's build image has none installed).
WB=wasm-bindgen
if ! command -v wasm-bindgen >/dev/null 2>&1; then
  ver=$(sed -n 's/^wasm-bindgen = "=\(.*\)"/\1/p' Cargo.toml)
  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) triple=x86_64-unknown-linux-musl ;;
    Linux-aarch64) triple=aarch64-unknown-linux-musl ;;
    *) echo "wasm-bindgen not found: cargo install wasm-bindgen-cli --version $ver --locked" >&2
       exit 1 ;;
  esac
  dir=target/tools/wasm-bindgen-$ver-$triple
  if [ ! -x "$dir/wasm-bindgen" ]; then
    mkdir -p target/tools
    curl -sSfL "https://github.com/wasm-bindgen/wasm-bindgen/releases/download/$ver/wasm-bindgen-$ver-$triple.tar.gz" |
      tar -xz -C target/tools
  fi
  WB=$dir/wasm-bindgen
fi
rm -rf web/pkg
# The terrain photographs are served beside the wasm, not embedded in it.
rm -rf web/terrain && mkdir -p web/terrain && cp assets/terrain/*.jpg web/terrain/
rm -rf web/models && mkdir -p web/models && cp assets/models/*.glb web/models/
"$WB" --target web --no-typescript --out-dir web/pkg \
  target/wasm32-unknown-unknown/release/flyby2.wasm

# Threaded build: std rebuilt with atomics (nightly), rayon on Web Workers.
# Rows are processed independently, so frames match the single build.  It is
# optional: any failure here only skips web/pkg-mt.
build_mt() {
  CARGO_TARGET_DIR=target/mt \
  RUSTFLAGS="-C target-feature=+atomics,+bulk-memory,+mutable-globals,+simd128 \
    -C link-arg=--shared-memory -C link-arg=--max-memory=2147483648 -C link-arg=--import-memory \
    -C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size \
    -C link-arg=--export=__tls_align -C link-arg=--export=__tls_base" \
    rustup run nightly cargo rustc --lib --release --target wasm32-unknown-unknown \
      --crate-type cdylib --no-default-features --features wasm-threads \
      -Z build-std=panic_abort,std &&
  rm -rf web/pkg-mt &&
  "$WB" --target web --no-typescript --out-dir web/pkg-mt \
    target/mt/wasm32-unknown-unknown/release/flyby2.wasm &&
  # wasm-bindgen-rayon's helper imports the package root ('../../..'), which
  # only a bundler resolves; point it at the module itself.
  for f in web/pkg-mt/snippets/*/src/workerHelpers.js; do
    sed -i.bak "s#import('../../..')#import('../../../flyby2.js')#" "$f" && rm -f "$f.bak" || return 1
  done
}
if [ "${FLYBY_NO_THREADS:-}" = "" ] && rustup run nightly rustc --version >/dev/null 2>&1; then
  if ! build_mt; then
    echo "threaded build failed: skipping web/pkg-mt (single-threaded build only)" >&2
    rm -rf web/pkg-mt
  fi
else
  echo "nightly toolchain not found: skipping the threaded build (web/pkg-mt)"
  rm -rf web/pkg-mt
fi

if command -v wasm-opt >/dev/null 2>&1; then
  for p in web/pkg web/pkg-mt; do
    [ -f "$p/flyby2_bg.wasm" ] || continue
    wasm-opt -O3 --enable-simd --enable-bulk-memory --enable-threads --enable-nontrapping-float-to-int \
      "$p/flyby2_bg.wasm" -o "$p/flyby2_bg.wasm"
  done
fi
ls -l web/pkg web/pkg-mt 2>/dev/null || true
