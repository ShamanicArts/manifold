#!/usr/bin/env bash
set -euo pipefail

# Publish all library crates in the Manifold workspace to crates.io in parallel
# topological waves (zero redundant sleep — Cargo waits for sparse-index visibility).
#
# Usage:
#   ./scripts/publish-crates.sh --package-check   # Local tarball + verify check (no network publish)
#   ./scripts/publish-crates.sh --dry-run         # Run cargo publish --dry-run on root crates
#   ./scripts/publish-crates.sh                   # Publish all crates in parallel topological waves
#   ./scripts/publish-crates.sh --no-verify       # Skip local verification build (use after CI/local verify)
#   ./scripts/publish-crates.sh --no-wait         # Do not sleep on crates.io new-crate rate limits
#
# Notes:
# - Crates already published at the workspace version are skipped automatically,
#   so JS-only releases (where Cargo.toml stays on an already-published version)
#   and partial retries finish in seconds.
# - Each crate inside a parallel wave uses its own isolated target dir so parallel
#   `cargo publish` workers never contend on Cargo's package-cache lock.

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
      sed -n '3,20p' "$0"
      exit 0
      ;;
    *)
      echo "Unknown argument: $arg" >&2
      exit 2
      ;;
  esac
done

VERSION="$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml","rb"))["workspace"]["package"]["version"])')"

# Exact topological waves computed from workspace Cargo.toml dependencies.
# Every crate in wave N depends only on crates in waves < N.
WAVES=(
  "manifold-node manifold-neural-rt manifold-services manifold-ui manifold-editor manifold-installer-core"
  "manifold-core manifold-neural-gen manifold-native-gui manifold-pack-compose manifold-pack-daw manifold-pack-fx manifold-pack-looper manifold-pack-neural manifold-pack-sampler manifold-pack-spatial manifold-pack-synth"
  "manifold-stream manifold-drumform manifold-host-clap manifold-io manifold-faust manifold-ydsp manifold-installer-host manifold-pack-spectral manifold-pack-tape"
  "manifold-pack-main manifold-blood"
  "manifold-native"
  "manifold-project-js"
  "manifold-plugin-host"
  "manifold-auv3 manifold-clap manifold-vst3"
  "manifold-audio"
)

CRATES=()
for wave in "${WAVES[@]}"; do
  for crate in $wave; do
    CRATES+=("$crate")
  done
done

WORK_ROOT="${TMPDIR:-$ROOT/target}"
mkdir -p "$WORK_ROOT"
WORK_TMP="$(mktemp -d "$WORK_ROOT/manifold-publish.XXXXXX")"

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

cleanup() {
  rm -rf "$ROOT/crates/manifold-editor/assets" "$WORK_TMP"
}
trap cleanup EXIT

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

echo "Manifold crates.io script — mode=${MODE}, version=${VERSION}, crates=${#CRATES[@]}, waves=${#WAVES[@]}"

# Fast path: if the final umbrella crate is already live at VERSION, check if all are live and exit early.
if [ "$MODE" = "publish" ] && already_published "manifold-audio"; then
  all_live=1
  for crate in "${CRATES[@]}"; do
    if ! already_published "$crate"; then
      all_live=0
      break
    fi
  done
  if [ "$all_live" -eq 1 ]; then
    echo "All ${#CRATES[@]} crates are already published at v${VERSION} on crates.io — nothing to do."
    exit 0
  fi
fi

stage_editor_assets

if [ "$MODE" = "package" ]; then
  for crate in manifold-node manifold-services; do
    echo "==> cargo package -p ${crate} (full build verification)"
    cargo package -p "$crate" --allow-dirty
  done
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
  for crate in manifold-node manifold-services; do
    echo "==> cargo publish --dry-run -p ${crate}"
    cargo publish --dry-run -p "$crate"
  done
  echo "Dry-run succeeded on root crates (dependent crates require upstream versions live on crates.io)."
  exit 0
fi

publish_one() {
  local crate="$1"
  local log_file="$WORK_TMP/${crate}.log"

  if already_published "$crate"; then
    echo "SKIP  ${crate} ${VERSION} (already on crates.io)"
    return 0
  fi

  local extra_flags=()
  if [ "$SKIP_VERIFY" -eq 1 ] || needs_no_verify "$crate"; then
    extra_flags+=(--no-verify)
  fi
  if [ "$crate" = "manifold-editor" ]; then
    extra_flags+=(--allow-dirty)
  fi

  local index_retries=0
  while true; do
    echo "PUB   ${crate} ${VERSION}..."
    set +e
    CARGO_TARGET_DIR="$WORK_TMP/target-${crate}" \
      cargo publish -p "$crate" "${extra_flags[@]}" >"$log_file" 2>&1
    local status=$?
    set -e

    if [ "$status" -eq 0 ]; then
      echo "OK    ${crate} ${VERSION} published"
      return 0
    fi

    local out
    out="$(cat "$log_file")"

    # Transient crates.io sparse-index propagation lag right after an upstream wave
    if echo "$out" | grep -qiE "failed to select a version for the requirement|no matching package named|failed to get \`manifold-"; then
      if [ "$index_retries" -lt 6 ]; then
        index_retries=$((index_retries + 1))
        echo "WAIT  ${crate} waiting 5s for crates.io index propagation (retry ${index_retries}/6)..."
        sleep 5
        continue
      fi
    fi

    if echo "$out" | grep -qiE "429|Too Many Requests|Please try again after|rate limit"; then
      if [ "$AUTO_WAIT" -eq 0 ]; then
        echo "RATE  ${crate} rate-limited; re-run later to resume automatically." >&2
        cat "$log_file" >&2
        return 1
      fi
      echo "RATE  ${crate} rate-limited by crates.io; sleeping 70s before retry..."
      sleep 70
      continue
    fi

    echo "FAIL  ${crate} (exit ${status}):" >&2
    cat "$log_file" >&2
    return "$status"
  done
}

wave_num=0
for wave in "${WAVES[@]}"; do
  wave_num=$((wave_num + 1))
  echo "==> Wave ${wave_num}/${#WAVES[@]}: ${wave}"
  pids=()
  names=()
  for crate in $wave; do
    publish_one "$crate" &
    pids+=($!)
    names+=("$crate")
  done

  wave_failed=0
  for i in "${!pids[@]}"; do
    if ! wait "${pids[$i]}"; then
      echo "Wave ${wave_num} failed on ${names[$i]}." >&2
      wave_failed=1
    fi
  done
  if [ "$wave_failed" -ne 0 ]; then
    exit 1
  fi
done

echo "Done! All ${#CRATES[@]} Manifold crates at v${VERSION} are published on crates.io."
