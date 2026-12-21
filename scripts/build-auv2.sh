#!/usr/bin/env bash
# Build a macOS Audio Unit v2 (.component) for an exported Manifold device by
# wrapping its CLAP with free-audio/clap-wrapper (MIT).
#
#   scripts/build-auv2.sh <export.json> [options]
#
#   --out <dir>                 Output directory (default: ./manifold-auv2)
#   --arch <universal|arm64|x86_64>
#                               Slices to build (default: universal)
#   --manufacturer-code <XXXX>  Four-character AU manufacturer code. Apple
#                               requires at least one uppercase letter and
#                               reserves all-lowercase codes. Default: the
#                               manifest's auv2.manufacturerCode, else derived
#                               from the vendor (with a warning: register a
#                               real one before shipping).
#   --subtype-code <xxxx>       Four-character AU subtype. Default: the
#                               manifest's auv2.subtypeCode, else derived
#                               stably from the plug-in id.
#   --clap-wrapper <dir>        Use an existing clap-wrapper checkout instead of
#                               cloning the pinned release.
#   --print-cmake               Print the generated CMakeLists.txt and exit.
#
# How it works
#   1. `manifold export --format clap --target <triple>` builds Manifold.clap
#      once per architecture through the normal exporter (same pack feature
#      gating, editor choice and bundle layout as every other export), and the
#      slices are joined with `lipo` into one universal .clap bundle.
#   2. A generated CMake project adds clap-wrapper as a subdirectory and calls
#      `target_add_auv2_wrapper(... MACOS_EMBEDDED_CLAP_LOCATION <clap>)`.
#      clap-wrapper's build helper loads that .clap at build time to read its
#      descriptor and generate the AU entry points and Info.plist, then copies
#      the .clap into `<Name>.component/Contents/PlugIns/`. The component is
#      self-contained: it does not search the user's CLAP folders.
#   3. The result is ad-hoc signed. Sign with a Developer ID and notarize
#      before distributing; validate with
#      `auval -v <aufx|aumu> <subtype> <manufacturer>` after copying it to
#      ~/Library/Audio/Plug-Ins/Components.
#
# Dependencies, all permissive: clap-wrapper (MIT), the CLAP SDK (MIT) and
# Apple's AudioUnitSDK (Apache-2.0), fetched by clap-wrapper's CPM download.
# Requires macOS, Xcode command-line tools, CMake >= 3.21, Node.js, and the
# Rust targets aarch64-apple-darwin / x86_64-apple-darwin.
set -euo pipefail

CLAP_WRAPPER_REPO="https://github.com/free-audio/clap-wrapper.git"
CLAP_WRAPPER_TAG="v0.18.0"

project_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

usage() {
  sed -n '2,24p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

manifest=""
out_dir="manifold-auv2"
arch="universal"
manufacturer_code=""
subtype_code=""
wrapper_dir=""
print_cmake=0
cli_path=""
standalone=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --out) out_dir="$2"; shift 2 ;;
    --arch) arch="$2"; shift 2 ;;
    --manufacturer-code) manufacturer_code="$2"; shift 2 ;;
    --subtype-code) subtype_code="$2"; shift 2 ;;
    --clap-wrapper) wrapper_dir="$2"; shift 2 ;;
    --cli) cli_path="$2"; shift 2 ;;
    --standalone) standalone=1; shift ;;
    --print-cmake) print_cmake=1; shift ;;
    -h|--help) usage; exit 0 ;;
    -*) echo "Unknown option: $1" >&2; usage >&2; exit 2 ;;
    *) manifest="$1"; shift ;;
  esac
done
[[ -n "$manifest" ]] || { usage >&2; exit 2; }
manifest="$(cd "$(dirname "$manifest")" && pwd)/$(basename "$manifest")"
mkdir -p "$out_dir"
out_dir="$(cd "$out_dir" && pwd)"

case "$arch" in
  universal) triples=(aarch64-apple-darwin x86_64-apple-darwin); cmake_archs="arm64;x86_64" ;;
  arm64) triples=(aarch64-apple-darwin); cmake_archs="arm64" ;;
  x86_64) triples=(x86_64-apple-darwin); cmake_archs="x86_64" ;;
  *) echo "--arch must be universal, arm64 or x86_64" >&2; exit 2 ;;
esac

# Product identity from the export manifest, plus stable default AU codes.
read_manifest() {
  node --input-type=module - "$manifest" "$manufacturer_code" "$subtype_code" <<'EOF'
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
const [path, manufacturerFlag, subtypeFlag] = process.argv.slice(2);
const m = JSON.parse(readFileSync(path, 'utf8'));
if (m.format !== 'manifold.plugin-export' || m.version !== 1)
  throw new Error(`Expected a manifold.plugin-export v1 manifest at ${path}`);
const code = (seed, first) => {
  const hash = createHash('sha256').update(seed).digest();
  const letters = 'abcdefghijklmnopqrstuvwxyz';
  const rest = [0, 1, 2, 3].map((i) => letters[hash[i] % 26]).join('');
  return (first + rest).slice(0, 4);
};
let derived = false;
let manufacturer = manufacturerFlag || m.auv2?.manufacturerCode;
if (!manufacturer) {
  manufacturer = code(`manifold.auv2.manufacturer/${m.vendor}`, 'M');
  derived = true;
}
const subtype = subtypeFlag || m.auv2?.subtypeCode || code(`manifold.auv2.subtype/${m.id}`, '');
const fourcc = (value, label) => {
  if (!/^[\x20-\x7e]{4}$/.test(value)) throw new Error(`${label} must be 4 printable ASCII characters`);
};
fourcc(manufacturer, 'Manufacturer code');
fourcc(subtype, 'Subtype code');
if (!/[A-Z]/.test(manufacturer))
  throw new Error('Manufacturer code needs an uppercase letter (Apple reserves all-lowercase codes)');
const safe = m.name.replace(/[^A-Za-z0-9 _-]+/g, '').trim() || 'ManifoldPlugin';
const lines = {
  NAME: safe,
  ID: m.id,
  VENDOR: m.vendor,
  VERSION: m.pluginVersion,
  TYPE: m.category === 'Instrument' ? 'aumu' : 'aufx',
  MANUFACTURER: manufacturer,
  SUBTYPE: subtype,
  DERIVED_MANUFACTURER: derived ? '1' : '0',
};
const shQuote = (v) => "'" + String(v).replace(/'/g, "'\\''") + "'";
for (const [key, value] of Object.entries(lines)) console.log(`${key}=${shQuote(value)}`);
EOF
}
eval "$(read_manifest)"
if [[ "$DERIVED_MANUFACTURER" == "1" ]]; then
  echo "warning: using derived AU manufacturer code '$MANUFACTURER'; pass --manufacturer-code or set auv2.manufacturerCode in $manifest before shipping." >&2
fi

clap_bundle="$out_dir/$NAME.clap"
build_dir="$out_dir/auv2-build"

write_cmake() {
  cat <<EOF
cmake_minimum_required(VERSION 3.21)
project(manifold-auv2 LANGUAGES C CXX OBJC OBJCXX)
set(CMAKE_CXX_STANDARD 17)
set(CLAP_WRAPPER_DOWNLOAD_DEPENDENCIES ON CACHE BOOL "" FORCE)
add_subdirectory("$wrapper_dir" clap-wrapper)

add_library(manifold_auv2 MODULE)
target_add_auv2_wrapper(
    TARGET manifold_auv2
    OUTPUT_NAME "$NAME"
    BUNDLE_IDENTIFIER "$ID"
    BUNDLE_VERSION "$VERSION"
    MANUFACTURER_NAME "$VENDOR"
    MANUFACTURER_CODE "$MANUFACTURER"
    SUBTYPE_CODE "$SUBTYPE"
    INSTRUMENT_TYPE "$TYPE"
    MACOS_EMBEDDED_CLAP_LOCATION "$clap_bundle"
)
EOF
}

if [[ "$print_cmake" == "1" ]]; then
  wrapper_dir="${wrapper_dir:-<clap-wrapper $CLAP_WRAPPER_TAG>}"
  write_cmake
  exit 0
fi

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "AUv2 builds need macOS (Audio Units and clap-wrapper's AU helper are Apple-only)." >&2
  echo "Run this script on the Mac; --print-cmake shows the generated project anywhere." >&2
  exit 1
fi
for tool in cmake node lipo codesign git; do
  if ! command -v "$tool" >/dev/null; then
    if [[ "$tool" == "cmake" ]]; then
      echo "Missing required tool: cmake (install with: brew install cmake)" >&2
    else
      echo "Missing required tool: $tool" >&2
    fi
    exit 1
  fi
done

# 1. One CLAP per architecture through the normal exporter, then one universal bundle.
if [[ -z "$cli_path" ]]; then
  if [[ -f "$project_root/packages/manifold/cli.js" ]]; then
    cli_path="$project_root/packages/manifold/cli.js"
  elif [[ -f "$project_root/../cli.js" ]]; then
    cli_path="$project_root/../cli.js"
  fi
fi
export_mode_args=()
if [[ "$standalone" == "1" || ! -f "$project_root/Cargo.toml" ]]; then
  export_mode_args=(--standalone)
else
  export_mode_args=(--repo "$project_root")
fi
slices=()
for triple in "${triples[@]}"; do
  rustup target add "$triple" >/dev/null
  node "$cli_path" export "$manifest" \
    --format clap --target "$triple" "${export_mode_args[@]}" --out "$out_dir/$triple"
  slices+=("$out_dir/$triple/$NAME.clap/Contents/MacOS/$NAME")
done
rm -rf "$clap_bundle"
cp -R "$out_dir/${triples[0]}/$NAME.clap" "$clap_bundle"
lipo -create "${slices[@]}" -output "$clap_bundle/Contents/MacOS/$NAME"
codesign --force --sign - "$clap_bundle"

# 2. clap-wrapper at the pinned release, wrapping the embedded CLAP.
if [[ -z "$wrapper_dir" ]]; then
  wrapper_dir="$out_dir/clap-wrapper-$CLAP_WRAPPER_TAG"
  if [[ ! -d "$wrapper_dir" ]]; then
    git clone --depth 1 --branch "$CLAP_WRAPPER_TAG" "$CLAP_WRAPPER_REPO" "$wrapper_dir"
  fi
fi
wrapper_dir="$(cd "$wrapper_dir" && pwd)"
mkdir -p "$build_dir"
write_cmake > "$build_dir/CMakeLists.txt"
cmake -S "$build_dir" -B "$build_dir/out" \
  -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_OSX_ARCHITECTURES="$cmake_archs" \
  -DCMAKE_OSX_DEPLOYMENT_TARGET=11.0
cmake --build "$build_dir/out" --config Release --target manifold_auv2

component="$(find "$build_dir/out" -name "$NAME.component" -type d -prune | head -n 1)"
[[ -n "$component" ]] || { echo "clap-wrapper did not produce $NAME.component" >&2; exit 1; }
rm -rf "$out_dir/$NAME.component"
cp -R "$component" "$out_dir/$NAME.component"
codesign --force --deep --sign - "$out_dir/$NAME.component"

echo "AUv2: $out_dir/$NAME.component ($TYPE $SUBTYPE $MANUFACTURER, $arch)"
echo "  Install: cp -R \"$out_dir/$NAME.component\" ~/Library/Audio/Plug-Ins/Components/"
echo "  Validate: auval -v $TYPE $SUBTYPE $MANUFACTURER"
