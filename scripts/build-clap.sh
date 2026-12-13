#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target_dir="${CARGO_TARGET_DIR:-$project_root/target}"
npm --prefix "$project_root/web" run build
cargo build --manifest-path "$project_root/Cargo.toml" -p manifold-clap -p manifold-editor --release
mkdir -p "$project_root/target/clap"

case "$(uname -s)" in
  Linux)
    cp "$target_dir/release/libmanifold_clap.so" "$project_root/target/clap/ManifoldFX.clap"
    cp "$target_dir/release/manifold-editor" "$project_root/target/clap/ManifoldFX-editor"
    rm -rf "$project_root/target/clap/assets"
    mkdir -p "$project_root/target/clap/assets"
    [ -f "$project_root/web/dist/index.html" ] && cp "$project_root/web/dist/index.html" "$project_root/target/clap/assets/"
    for dir in assets fonts; do
      if [ -d "$project_root/web/dist/$dir" ]; then
        cp -a "$project_root/web/dist/$dir" "$project_root/target/clap/assets/$dir"
      fi
    done
    ;;
  Darwin)
    echo "macOS CLAP bundle packaging is not implemented yet." >&2
    exit 1
    ;;
  *)
    echo "CLAP packaging is currently supported on Linux only." >&2
    exit 1
    ;;
esac

echo "$project_root/target/clap/ManifoldFX.clap"
