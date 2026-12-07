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
"$WB" --target web --no-typescript --out-dir web/pkg \
  target/wasm32-unknown-unknown/release/flyby2.wasm
if command -v wasm-opt >/dev/null 2>&1; then
  wasm-opt -O3 --enable-simd --enable-bulk-memory --enable-nontrapping-float-to-int \
    web/pkg/flyby2_bg.wasm -o web/pkg/flyby2_bg.wasm
fi
ls -l web/pkg
