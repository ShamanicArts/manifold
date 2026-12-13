#!/usr/bin/env bash
set -euo pipefail
repo_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target_dir="${CARGO_TARGET_DIR:-$repo_dir/target}"
# Lean core runtime (no FX monolith baked in) + modular FX pack on manifold-node-v1 ABI.
cargo build --manifest-path "$repo_dir/Cargo.toml" -p manifold-web --no-default-features --target wasm32-unknown-unknown --release
cargo build --manifest-path "$repo_dir/Cargo.toml" -p manifold-pack-fx --target wasm32-unknown-unknown --release
mkdir -p "$repo_dir/packages/manifold/runtime/packs"
cp "$target_dir/wasm32-unknown-unknown/release/manifold_web.wasm" "$repo_dir/packages/manifold/runtime/manifold.wasm"
cp "$target_dir/wasm32-unknown-unknown/release/manifold_pack_fx.wasm" "$repo_dir/packages/manifold/runtime/packs/manifold-fx.wasm"
cp "$repo_dir/web/src/audio/worklet-processor.js" "$repo_dir/packages/manifold/runtime/worklet-processor.js"
