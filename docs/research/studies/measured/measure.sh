#!/usr/bin/env bash
set -euo pipefail
root="$(cd "${1:?supply Manifold checkout with measured FOA}" && pwd)"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-1}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/.measurement-build}"
cargo build --release --locked --manifest-path "$root/Cargo.toml" -p manifold-pack-spatial
deps="$CARGO_TARGET_DIR/release/deps"
rustc -O --edition=2024 -L dependency="$deps" --extern manifold_pack_spatial="$deps/libmanifold_pack_spatial.rlib" measure.rs -o "$CARGO_TARGET_DIR/measured-fit"
python3 read-kemar.py | "$CARGO_TARGET_DIR/measured-fit"
