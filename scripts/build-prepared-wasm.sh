#!/usr/bin/env bash
# Shared-memory artifact for opt-in BrowserGraphHost prepared execution.
# Lean like manifold.wasm: FX packs load dynamically via manifold-node-v1.
set -euo pipefail
repo_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# Separate subdir: shared-memory RUSTFLAGS + build-std must not thrash the normal wasm32 cache.
target_dir="${CARGO_TARGET_DIR:-$repo_dir/target}/prepared-worklet"
export RUSTFLAGS="-C target-feature=+atomics,+bulk-memory,+mutable-globals,+simd128 -C link-arg=--shared-memory -C link-arg=--import-memory -C link-arg=--export-memory -C link-arg=--initial-memory=16777216 -C link-arg=--max-memory=536870912 -C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size -C link-arg=--export=__tls_align -C link-arg=--export=__stack_pointer --remap-path-prefix=$repo_dir=/manifold --remap-path-prefix=${HOME:-/home}=/home"
# MANIFOLD_ALLOCATION_PROBE=1 builds the test-only counting allocator so tests can
# assert zero Rust allocations inside process(). Never ship that artifact.
features=prepared-worklet
if [[ "${MANIFOLD_ALLOCATION_PROBE:-0}" == 1 ]]; then features=allocation-probe; fi
cargo +nightly build -Z build-std=std,panic_abort --manifest-path "$repo_dir/Cargo.toml" \
  -p manifold-web --no-default-features --features "$features" --target wasm32-unknown-unknown --profile wasm-release \
  --target-dir "$target_dir"
mkdir -p "$repo_dir/packages/manifold/runtime"
cp "$target_dir/wasm32-unknown-unknown/wasm-release/manifold_web.wasm" \
  "$repo_dir/packages/manifold/runtime/manifold-prepared.wasm"
