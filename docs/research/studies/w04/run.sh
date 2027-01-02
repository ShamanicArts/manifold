#!/usr/bin/env bash
# Build three probe-specific Linux VST3 modules with only the spatial pack.
set -euo pipefail
repo="$(cd "${1:?Pass a Manifold checkout}" && pwd)"
here="$(cd "$(dirname "$0")" && pwd)"
shift
if [[ "$#" -gt 1 || ( "$#" -eq 1 && "$1" != "--baseline" ) ]]; then
  printf '%s\n' 'Optional second argument is --baseline' >&2
  exit 2
fi
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
cp -R "$here/probe" "$here/fixture.mjs" "$here/check-pack.mjs" "$here/sweep.py" "$work/"
cd "$work"
ln -s "$repo" base
export CARGO_TARGET_DIR="${W04_TARGET:-$work/target}"
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=1
node fixture.mjs
cargo build --locked --manifest-path probe/Cargo.toml
for mode in wire named pairs; do
  MANIFOLD_EXPORT_CONFIG="$work/$mode/export.json" \
    cargo build --locked --manifest-path base/Cargo.toml -p manifold-vst3 \
      --no-default-features --features export-symbols,pack-spatial
  dest="$mode/W04-$mode.vst3/Contents/x86_64-linux"
  mkdir -p "$dest"
  cp "$CARGO_TARGET_DIR/debug/libmanifold_vst3.so" "$dest/W04-$mode.so"
done
python3 sweep.py "$@"
node check-pack.mjs base/packages/manifold/runtime/packs/manifold-spatial.wasm "$@"
if [[ -n "${W04_OUT:-}" ]]; then
  mkdir -p "$W04_OUT"
  cp ./*.json "$W04_OUT/"
fi
