#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target_dir="${CARGO_TARGET_DIR:-$project_root/target}"
if [[ "$(uname -s)" != Linux || "$(uname -m)" != x86_64 ]]; then
  echo "The first VST3 bundle target is Linux x86_64." >&2
  exit 1
fi

npm --prefix "$project_root/web" run build
cargo build --manifest-path "$project_root/Cargo.toml" -p manifold-vst3 -p manifold-editor --release
bundle="$project_root/target/vst3/ManifoldFX.vst3"
mkdir -p "$bundle/Contents/x86_64-linux" "$bundle/Contents/Resources"
cp "$target_dir/release/libmanifold_vst3.so" "$bundle/Contents/x86_64-linux/ManifoldFX.so"
cp "$target_dir/release/manifold-editor" "$bundle/Contents/x86_64-linux/ManifoldFX-editor"
rm -rf "$bundle/Contents/Resources/assets"
mkdir -p "$bundle/Contents/Resources/assets"
[ -f "$project_root/web/dist/index.html" ] && cp "$project_root/web/dist/index.html" "$bundle/Contents/Resources/assets/"
for dir in assets fonts; do
  if [ -d "$project_root/web/dist/$dir" ]; then
    cp -a "$project_root/web/dist/$dir" "$bundle/Contents/Resources/assets/$dir"
  fi
done
echo "$bundle"
