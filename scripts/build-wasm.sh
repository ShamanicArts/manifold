#!/usr/bin/env bash
set -euo pipefail
repo_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target_dir="${CARGO_TARGET_DIR:-$repo_dir/target}"
cargo build --manifest-path "$repo_dir/Cargo.toml" -p manifold-web --target wasm32-unknown-unknown --release
mkdir -p "$repo_dir/web/public"
cp "$target_dir/wasm32-unknown-unknown/release/manifold_web.wasm" "$repo_dir/web/public/manifold_filter.wasm"
mkdir -p "$repo_dir/packages/manifold/runtime"
cp "$repo_dir/web/public/manifold_filter.wasm" "$repo_dir/packages/manifold/runtime/manifold_filter.wasm"
cp "$repo_dir/web/src/audio/filter-processor.js" "$repo_dir/packages/manifold/runtime/filter-processor.js"
