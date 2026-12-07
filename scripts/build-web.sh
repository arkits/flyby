#!/bin/sh
# Build the browser version into web/pkg (serve web/ statically).
# Needs the wasm-bindgen CLI matching the crate version:
#   cargo install wasm-bindgen-cli --version 0.2.130 --locked
set -e
cd "$(dirname "$0")/.."
rustup target add wasm32-unknown-unknown >/dev/null 2>&1 || true
# SIMD (wasm simd128; every current browser): LLVM auto-vectorises without
# reassociating floats, so frames stay bit-identical to the scalar build.
RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+simd128" \
  cargo rustc --lib --release --target wasm32-unknown-unknown --crate-type cdylib
rm -rf web/pkg
wasm-bindgen --target web --no-typescript --out-dir web/pkg \
  target/wasm32-unknown-unknown/release/flyby2.wasm
if command -v wasm-opt >/dev/null 2>&1; then
  wasm-opt -O3 --enable-simd --enable-bulk-memory --enable-nontrapping-float-to-int \
    web/pkg/flyby2_bg.wasm -o web/pkg/flyby2_bg.wasm
fi
ls -l web/pkg
