#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target_dir="${CARGO_TARGET_DIR:-$project_root/target}"
if [[ "$(uname -s)" != Linux ]]; then
  echo "Use 'manifold export <device.js> --format vst3' on $(uname -s)/$(uname -m) (this legacy script packages Linux only)." >&2
  exit 1
fi
case "$(uname -m)" in
  x86_64) vst3_arch="x86_64-linux" ;;
  aarch64|arm64) vst3_arch="aarch64-linux" ;;
  *)
    echo "Unsupported Linux architecture $(uname -m) for legacy VST3 script; use 'manifold export'." >&2
    exit 1
    ;;
esac

# A product manifest carries the Device face. Use the same offline renderer
# as the CLI for those builds, keeping the workbench for the development shell.
if [[ -n "${MANIFOLD_EXPORT_CONFIG:-}" ]]; then
  npm --prefix "$project_root/web" run build:editor
else
  npm --prefix "$project_root/web" run build
fi
cargo build --manifest-path "$project_root/Cargo.toml" -p manifold-vst3 -p manifold-editor --release
bundle="$project_root/target/vst3/Manifold.vst3"
mkdir -p "$bundle/Contents/$vst3_arch" "$bundle/Contents/Resources"
cp "$target_dir/release/libmanifold_vst3.so" "$bundle/Contents/$vst3_arch/Manifold.so"
cp "$target_dir/release/manifold-editor" "$bundle/Contents/$vst3_arch/manifold-editor"
rm -rf "$bundle/Contents/Resources/assets"
mkdir -p "$bundle/Contents/Resources/assets"
if [[ -n "${MANIFOLD_EXPORT_CONFIG:-}" ]]; then
  cp -a "$project_root/web/dist/editor/." "$bundle/Contents/Resources/assets/"
else
  [ -f "$project_root/web/dist/index.html" ] && cp "$project_root/web/dist/index.html" "$bundle/Contents/Resources/assets/"
  for dir in assets fonts; do
    if [ -d "$project_root/web/dist/$dir" ]; then
      cp -a "$project_root/web/dist/$dir" "$bundle/Contents/Resources/assets/$dir"
    fi
  done
fi
echo "$bundle"
