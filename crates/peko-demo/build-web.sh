#!/bin/sh
# Builds the browser demo into the directory given, target/demo by default.
# Needs the wasm32-unknown-unknown target and the wasm-bindgen CLI of the
# version in Cargo.lock.
set -eu
cd "$(dirname "$0")/../.."
out="${1:-target/demo}"
cargo build --locked -p peko-demo --target wasm32-unknown-unknown --profile web
wasm-bindgen --target web --no-typescript --remove-name-section --remove-producers-section \
  --out-dir "$out" target/wasm32-unknown-unknown/web/peko_demo.wasm
cp crates/peko-demo/web/index.html "$out/"
