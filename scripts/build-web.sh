#!/bin/sh
# Build the browser version into web/ (serve that directory statically).
set -e
cd "$(dirname "$0")/.."
rustup target add wasm32-unknown-unknown >/dev/null 2>&1 || true
cargo rustc --lib --release --target wasm32-unknown-unknown --crate-type cdylib
cp target/wasm32-unknown-unknown/release/flyby2.wasm web/flyby2.wasm
if command -v wasm-opt >/dev/null 2>&1; then
  wasm-opt -O3 web/flyby2.wasm -o web/flyby2.wasm
fi
ls -l web/flyby2.wasm
