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
rm -rf web/pkg
wasm-bindgen --target web --no-typescript --out-dir web/pkg \
  target/wasm32-unknown-unknown/release/flyby2.wasm

# Threaded build: std rebuilt with atomics (nightly), rayon on Web Workers.
# Rows are processed independently, so frames match the single build.
if [ "${FLYBY_NO_THREADS:-}" = "" ] && rustup run nightly rustc --version >/dev/null 2>&1; then
  CARGO_TARGET_DIR=target/mt \
  RUSTFLAGS="-C target-feature=+atomics,+bulk-memory,+mutable-globals,+simd128 \
    -C link-arg=--shared-memory -C link-arg=--max-memory=2147483648 -C link-arg=--import-memory \
    -C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size \
    -C link-arg=--export=__tls_align -C link-arg=--export=__tls_base" \
    rustup run nightly cargo rustc --lib --release --target wasm32-unknown-unknown \
      --crate-type cdylib --no-default-features --features wasm-threads \
      -Z build-std=panic_abort,std
  rm -rf web/pkg-mt
  wasm-bindgen --target web --no-typescript --out-dir web/pkg-mt \
    target/mt/wasm32-unknown-unknown/release/flyby2.wasm
  # wasm-bindgen-rayon's helper imports the package root ('../../..'), which
  # only a bundler resolves; point it at the module itself.
  for f in web/pkg-mt/snippets/*/src/workerHelpers.js; do
    sed -i.bak "s#import('../../..')#import('../../../flyby2.js')#" "$f" && rm -f "$f.bak"
  done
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
ls -l web/pkg web/pkg-mt 2>/dev/null
