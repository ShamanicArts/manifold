#!/usr/bin/env bash
set -euo pipefail
repo_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target_dir="${CARGO_TARGET_DIR:-$repo_dir/target}"
release_dir="$target_dir/wasm32-unknown-unknown/wasm-release"
packs_dir="$repo_dir/packages/manifold/runtime/packs"
export RUSTFLAGS="-C target-feature=+simd128 --remap-path-prefix=$repo_dir=/manifold --remap-path-prefix=${HOME:-/home}=/home ${RUSTFLAGS:-}"

# Lean core runtime: no FX, no pure spectral nodes, no tape deck baked in.
# Each pack is a separate cargo invocation so feature unification never
# re-enables a pack's module exports inside manifold.wasm.
cargo build --manifest-path "$repo_dir/Cargo.toml" -p manifold-web --no-default-features --target wasm32-unknown-unknown --profile wasm-release
mkdir -p "$packs_dir"
cp "$release_dir/manifold_web.wasm" "$repo_dir/packages/manifold/runtime/manifold.wasm"

# Dynamic manifold-node-v1 & standalone packs: crate name -> runtime/packs/<file>.
for pack in fx synth spatial daw compose spectral main sampler looper tape neural analysis; do
  cargo build --manifest-path "$repo_dir/Cargo.toml" -p "manifold-pack-$pack" --target wasm32-unknown-unknown --profile wasm-release
  cp "$release_dir/manifold_pack_$pack.wasm" "$packs_dir/manifold-$pack.wasm"
done

ls -l "$repo_dir/packages/manifold/runtime/manifold.wasm" "$packs_dir"/*.wasm
