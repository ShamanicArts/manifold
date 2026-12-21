#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target_dir="${CARGO_TARGET_DIR:-$project_root/target}"
# A product manifest carries the Device face. Use the same offline renderer
# as the CLI for those builds, keeping the workbench for the development shell.
if [[ -n "${MANIFOLD_EXPORT_CONFIG:-}" ]]; then
  npm --prefix "$project_root/web" run build:editor
else
  npm --prefix "$project_root/web" run build
fi
cargo build --manifest-path "$project_root/Cargo.toml" -p manifold-clap -p manifold-editor --release
mkdir -p "$project_root/target/clap"

case "$(uname -s)" in
  Linux)
    cp "$target_dir/release/libmanifold_clap.so" "$project_root/target/clap/Manifold.clap"
    cp "$target_dir/release/manifold-editor" "$project_root/target/clap/manifold-editor"
    rm -rf "$project_root/target/clap/assets"
    mkdir -p "$project_root/target/clap/assets"
    if [[ -n "${MANIFOLD_EXPORT_CONFIG:-}" ]]; then
      cp -a "$project_root/web/dist/editor/." "$project_root/target/clap/assets/"
    else
      [ -f "$project_root/web/dist/index.html" ] && cp "$project_root/web/dist/index.html" "$project_root/target/clap/assets/"
      for dir in assets fonts; do
        if [ -d "$project_root/web/dist/$dir" ]; then
          cp -a "$project_root/web/dist/$dir" "$project_root/target/clap/assets/$dir"
        fi
      done
    fi
    ;;
  Darwin)
    echo "Use 'manifold export <device.js> --format clap' for macOS CLAP bundles (this legacy script packages Linux only)." >&2
    exit 1
    ;;
  *)
    echo "Use 'manifold export <device.js> --format clap' on $(uname -s) (this legacy script packages Linux only)." >&2
    exit 1
    ;;
esac

echo "$project_root/target/clap/Manifold.clap"
