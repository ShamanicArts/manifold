#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PKG_DIR="$ROOT_DIR/packages/manifold"

"$ROOT_DIR/scripts/build-wasm.sh"
bash "$ROOT_DIR/scripts/build-prepared-wasm.sh"
npm --prefix "$ROOT_DIR/web" run build:editor

mkdir -p "$PKG_DIR/runtime/editor" "$PKG_DIR/runtime/apple/macos" "$PKG_DIR/runtime/apple/include"
cp "$ROOT_DIR/web/dist/editor/index.html" \
   "$ROOT_DIR/web/dist/editor/editor.js" \
   "$ROOT_DIR/web/dist/editor/editor.css" \
   "$ROOT_DIR/web/dist/editor/modules.json" \
   "$PKG_DIR/runtime/editor/"
cp "$ROOT_DIR/scripts/build-auv2.sh" "$ROOT_DIR/scripts/build-auv3.sh" "$PKG_DIR/runtime/apple/"
cp "$ROOT_DIR/crates/manifold-auv3/macos/"* "$PKG_DIR/runtime/apple/macos/"
cp "$ROOT_DIR/crates/manifold-auv3/include/"* "$PKG_DIR/runtime/apple/include/"
