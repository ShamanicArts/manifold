#!/usr/bin/env bash
set -euo pipefail

# Publish all library crates in the Manifold workspace to crates.io in strict
# topological dependency order.
#
# Usage:
#   ./scripts/publish-crates.sh --package-check   # Local tarball + verify check (no network publish)
#   ./scripts/publish-crates.sh --dry-run         # Run cargo publish --dry-run on root crates
#   ./scripts/publish-crates.sh                   # Publish all crates to crates.io (skips already-published versions)
#   ./scripts/publish-crates.sh --no-verify       # Skip local verification build (use after verifying on build host)
#   ./scripts/publish-crates.sh --no-wait         # Do not sleep on crates.io new-crate rate limits
#
# Notes:
# - First-time publication of brand-new crates on crates.io is rate-limited
#   (5 crates in initial burst, then 1 every 10 minutes). This script skips
#   any crate@version already on crates.io and automatically retries after
#   the cooldown unless --no-wait is passed.
# - Subsequent releases (updates to existing crates) publish cleanly in ~1-2 min.

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

MODE="publish"
AUTO_WAIT=1
SKIP_VERIFY=0
for arg in "$@"; do
  case "$arg" in
    --package-check) MODE="package" ;;
    --dry-run) MODE="dry-run" ;;
    --no-wait) AUTO_WAIT=0 ;;
    --no-verify) SKIP_VERIFY=1 ;;
    -h|--help)
      sed -n '3,21p' "$0"
      exit 0
      ;;
    *)
      echo "Unknown argument: $arg" >&2
      exit 2
      ;;
  esac
done

VERSION="$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml","rb"))["workspace"]["package"]["version"])')"

# Exact topological wave order across all 23 publishable library crates,
# front-loading the core Rust SDK so the initial crates.io burst publishes
# manifold-node, manifold-core, manifold-faust, manifold-pack-fx, manifold-pack-synth first.
CRATES=(
  # Priority burst (topologically valid: core + node + faust + flagship packs)
  manifold-node
  manifold-core
  manifold-faust
  manifold-pack-fx
  manifold-pack-synth
  # Remaining standalone DSP packs (depend only on manifold-node)
  manifold-pack-spatial
  manifold-pack-daw
  manifold-pack-compose
  manifold-pack-sampler
  manifold-pack-looper
  # Dependent DSP packs (depend on sampler / looper / core)
  manifold-pack-spectral
  manifold-pack-tape
  manifold-pack-main
  # Host services, UI, native runtime, plug-in format adapters, and one-liner umbrella crate
  manifold-services
  manifold-ui
  manifold-editor
  manifold-native-gui
  manifold-native
  manifold-project-js
  manifold-plugin-host
  manifold-clap
  manifold-vst3
  manifold-auv3
  manifold-audio
)

# Stage the built standard Manifold web UI bundle into crates/manifold-editor/assets
# so published crates.io tarballs embed the standard web face without a monorepo checkout.
stage_editor_assets() {
  if [ ! -f "$ROOT/web/dist/editor/editor.js" ]; then
    echo "==> Building standard web editor bundle (npm --prefix web run build:editor)"
    npm --prefix "$ROOT/web" run build:editor
  fi
  rm -rf "$ROOT/crates/manifold-editor/assets"
  mkdir -p "$ROOT/crates/manifold-editor/assets"
  for f in index.html editor.js editor.css modules.json; do
    cp "$ROOT/web/dist/editor/$f" "$ROOT/crates/manifold-editor/assets/$f"
  done
}

cleanup_editor_assets() {
  rm -rf "$ROOT/crates/manifold-editor/assets"
}
trap cleanup_editor_assets EXIT
stage_editor_assets

# Crates that need --no-verify on headless Linux (GTK/WebKit headers for manifold-editor)
needs_no_verify() {
  case "$1" in
    manifold-editor|manifold-ui) return 0 ;;
    *) return 1 ;;
  esac
}

already_published() {
  local crate="$1"
  local code
  code="$(curl -s -o /dev/null -w '%{http_code}' \
    -A "manifold-publish-script (https://github.com/ShamanicArts/manifold)" \
    "https://crates.io/api/v1/crates/${crate}/${VERSION}")"
  [ "$code" = "200" ]
}

echo "Manifold crates.io script — mode=${MODE}, version=${VERSION}, crates=${#CRATES[@]}"

if [ "$MODE" = "package" ]; then
  # Full build+verify package check on root crates (zero internal deps).
  for crate in manifold-node manifold-services; do
    echo "==> cargo package -p ${crate} (full build verification)"
    cargo package -p "$crate" --allow-dirty
  done
  # Package all 21 crates together so Cargo resolves intra-workspace versions
  # locally before the first crates.io push.
  pkg_args=()
  for crate in "${CRATES[@]}"; do
    pkg_args+=(-p "$crate")
  done
  echo "==> cargo package --allow-dirty --no-verify (${#CRATES[@]} crates)"
  cargo package --allow-dirty --no-verify "${pkg_args[@]}"
  echo "All ${#CRATES[@]} crates packaged cleanly."
  exit 0
fi

if [ "$MODE" = "dry-run" ]; then
  for crate in "${CRATES[@]}"; do
    if [ "$crate" = "manifold-node" ] || [ "$crate" = "manifold-services" ]; then
      echo "==> cargo publish --dry-run -p ${crate}"
      cargo publish --dry-run -p "$crate"
    fi
  done
  echo "Dry-run succeeded on root crates (dependent crates require upstream versions live on crates.io)."
  exit 0
fi

for crate in "${CRATES[@]}"; do
  if already_published "$crate"; then
    echo "SKIP  ${crate} ${VERSION} (already on crates.io)"
    continue
  fi

  extra_flags=()
  if [ "$SKIP_VERIFY" -eq 1 ] || needs_no_verify "$crate"; then
    extra_flags+=(--no-verify)
  fi
  if [ "$crate" = "manifold-editor" ]; then
    extra_flags+=(--allow-dirty)
  fi

  while true; do
    echo "PUB   ${crate} ${VERSION}..."
    set +e
    out="$(cargo publish -p "$crate" "${extra_flags[@]}" 2>&1)"
    status=$?
    set -e
    echo "$out"

    if [ "$status" -eq 0 ]; then
      echo "OK    ${crate} ${VERSION} published. Waiting 15s for crates.io index..."
      sleep 15
      break
    fi

    if echo "$out" | grep -qiE "429|Too Many Requests|Please try again after|rate limit"; then
      if [ "$AUTO_WAIT" -eq 0 ]; then
        echo "Rate-limited on ${crate}; re-run later to resume automatically." >&2
        exit 1
      fi
      echo "Rate-limited by crates.io on ${crate}; sleeping 610s before retry..."
      sleep 610
      continue
    fi

    echo "FAILED publishing ${crate} (exit ${status})." >&2
    exit "$status"
  done
done

echo "Done! All ${#CRATES[@]} Manifold crates at v${VERSION} are published on crates.io."
