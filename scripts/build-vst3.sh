#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [[ "$(uname -s)" != Linux || "$(uname -m)" != x86_64 ]]; then
  echo "The first VST3 bundle target is Linux x86_64." >&2
  exit 1
fi

npm --prefix "$project_root/web" run build
cargo build --manifest-path "$project_root/Cargo.toml" -p manifold-vst3 -p manifold-editor --release
bundle="$project_root/target/vst3/ManifoldFX.vst3"
mkdir -p "$bundle/Contents/x86_64-linux" "$bundle/Contents/Resources"
cp "$project_root/target/release/libmanifold_vst3.so" "$bundle/Contents/x86_64-linux/ManifoldFX.so"
cp "$project_root/target/release/manifold-editor" "$bundle/Contents/x86_64-linux/ManifoldFX-editor"
mkdir -p "$bundle/Contents/Resources/assets/assets"
for page in index.html fx-module.html graph-module.html filter.html main-looper.html; do
  [ -f "$project_root/web/dist/$page" ] && cp "$project_root/web/dist/$page" "$bundle/Contents/Resources/assets/"
done
if [ -d "$project_root/web/dist/ui" ]; then
  mkdir -p "$bundle/Contents/Resources/assets/ui"
  cp -a "$project_root/web/dist/ui/." "$bundle/Contents/Resources/assets/ui/"
fi
if [ -d "$project_root/web/dist/assets" ]; then
  cp -a "$project_root/web/dist/assets/." "$bundle/Contents/Resources/assets/assets/"
fi
echo "$bundle"
