#!/usr/bin/env bash
set -euo pipefail
root="$(cd "${1:?supply Manifold checkout}" && pwd)"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-1}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/.ir-build}"
cargo build --locked --release --manifest-path "$root/Cargo.toml" -p manifold-pack-fx
deps="$CARGO_TARGET_DIR/release/deps"
rustc -O --edition=2024 -L dependency="$deps" --extern manifold_pack_fx="$deps/libmanifold_pack_fx.rlib" probe.rs -o "$CARGO_TARGET_DIR/probe"
"$CARGO_TARGET_DIR/probe"
python3 schedule.py
node abi.mjs "$root/packages/manifold/runtime/packs/manifold-fx.wasm"
