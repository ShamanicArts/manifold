#!/usr/bin/env bash
# Build a macOS Audio Unit v3 (.app + embedded .appex) directly from Manifold's
# MIT-licensed `manifold-auv3` staticlib + zero-WebView native egui NSView UI.
#
# Usage:
#   scripts/build-auv3.sh [export.json] [options]
#
# Options:
#   --out <dir>                 Output directory (default: ./manifold-auv3-out)
#   --arch <arm64|x86_64|universal>
#                               Target architecture (default: host arch on macOS)
#   --manufacturer-code <XXXX>  4-char AU manufacturer code (must include >=1 uppercase)
#   --subtype-code <xxxx>       4-char AU subtype code
#   --type <aumu|aufx>          Override AU component type
#   --register                  Run `pluginkit -a` on the built .appex after signing
#   --validate                  Run `auval -v <type> <subtype> <manufacturer>` after registering
#
# Requires macOS with Xcode Command Line Tools (`clang++`, `codesign`) and Rust.
# Zero CMake, zero GPL, zero WebView required.
set -euo pipefail

project_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

usage() {
  sed -n '2,18p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

manifest=""
out_dir="$project_root/manifold-auv3-out"
arch=""
manufacturer_code=""
subtype_code=""
type_override=""
do_register=0
do_validate=0
prebuilt_staticlib=""
macos_src_override=""
inc_dir_override=""
assets_dir=""
use_webview=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out) out_dir="$2"; shift 2 ;;
    --arch) arch="$2"; shift 2 ;;
    --manufacturer-code) manufacturer_code="$2"; shift 2 ;;
    --subtype-code) subtype_code="$2"; shift 2 ;;
    --type) type_override="$2"; shift 2 ;;
    --staticlib) prebuilt_staticlib="$2"; shift 2 ;;
    --macos-src) macos_src_override="$2"; shift 2 ;;
    --inc-dir) inc_dir_override="$2"; shift 2 ;;
    --assets-dir) assets_dir="$2"; use_webview=1; shift 2 ;;
    --webview) use_webview=1; shift ;;
    --register) do_register=1; shift ;;
    --validate) do_register=1; do_validate=1; shift ;;
    -h|--help) usage; exit 0 ;;
    -*) echo "Unknown option: $1" >&2; usage >&2; exit 2 ;;
    *) manifest="$1"; shift ;;
  esac
done

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "AUv3 builds require macOS (AudioToolbox / CoreAudioKit / pluginkit / auval)." >&2
  exit 1
fi

if [[ -z "$arch" ]]; then
  host_arch="$(uname -m)"
  if [[ "$host_arch" == "arm64" ]]; then
    arch="arm64"
  else
    arch="x86_64"
  fi
fi

case "$arch" in
  arm64) triples=(aarch64-apple-darwin); clang_archs=(-arch arm64) ;;
  x86_64) triples=(x86_64-apple-darwin); clang_archs=(-arch x86_64) ;;
  universal) triples=(aarch64-apple-darwin x86_64-apple-darwin); clang_archs=(-arch arm64 -arch x86_64) ;;
  *) echo "--arch must be arm64, x86_64, or universal" >&2; exit 2 ;;
esac

mkdir -p "$out_dir"
out_dir="$(cd "$out_dir" && pwd)"

# Defaults for standalone Manifold Graph AUv3 (when no export.json is passed)
NAME="Manifold Graph"
SAFE_NAME="ManifoldGraph"
ID="arts.shamanic.manifold.graph"
VENDOR="Shamanic Arts"
VERSION="$(
  sed -n 's/^version = "\([^"]*\)"/\1/p' "$project_root/Cargo.toml" 2>/dev/null | head -n 1
)"
VERSION="${VERSION:-0.2.0}"
TYPE="aumu"
MANUFACTURER="Shmn"
SUBTYPE="mngr"
CARGO_FEATURES=""

if [[ -n "$manifest" ]]; then
  manifest="$(cd "$(dirname "$manifest")" && pwd)/$(basename "$manifest")"
  eval "$(python3 - "$manifest" "$manufacturer_code" "$subtype_code" <<'PY'
import hashlib, json, re, shlex, sys
path, mfg_flag, sub_flag = sys.argv[1:4]
m = json.load(open(path, 'r', encoding='utf-8'))
if m.get('format') != 'manifold.plugin-export' or m.get('version') != 1:
    raise SystemExit(f"Expected manifold.plugin-export v1 manifest at {path}")
def code(seed, first=''):
    h = hashlib.sha256(seed.encode()).digest()
    letters = 'abcdefghijklmnopqrstuvwxyz'
    rest = ''.join(letters[h[i] % 26] for i in range(4))
    return (first + rest)[:4]
mfg = mfg_flag or (m.get('auv3') or {}).get('manufacturerCode') or (m.get('auv2') or {}).get('manufacturerCode') or code(f"manifold.au.mfg/{m['vendor']}", 'M')
sub = sub_flag or (m.get('auv3') or {}).get('subtypeCode') or (m.get('auv2') or {}).get('subtypeCode') or code(f"manifold.au.sub/{m['id']}")
safe = re.sub(r'[^A-Za-z0-9]+', '', m['name']) or 'ManifoldPlugin'
au_type = 'aumu' if m.get('category') == 'Instrument' else 'aufx'
for k, v in {
    'NAME': m['name'],
    'SAFE_NAME': safe,
    'ID': m['id'],
    'VENDOR': m['vendor'],
    'VERSION': m.get('pluginVersion', '0.1.0'),
    'TYPE': au_type,
    'MANUFACTURER': mfg,
    'SUBTYPE': sub,
}.items():
    print(f"{k}={shlex.quote(str(v))}")
PY
)"
fi

[[ -n "$manufacturer_code" ]] && MANUFACTURER="$manufacturer_code"
[[ -n "$subtype_code" ]] && SUBTYPE="$subtype_code"
[[ -n "$type_override" ]] && TYPE="$type_override"

# Convert semver X.Y.Z to Apple AU integer version ((X<<16)|(Y<<8)|Z) and XML-escape plist fields
eval "$(python3 - "$VERSION" "$NAME" "$VENDOR" "$ID" "$MANUFACTURER" "$SUBTYPE" "$TYPE" <<'PY'
import shlex, sys
from xml.sax.saxutils import escape
ver, name, vendor, bundle_id, mfg, sub, au_type = sys.argv[1:8]
parts = [int(x) if x.isdigit() else 0 for x in (ver.split('.') + ['0', '0', '0'])[:3]]
au_ver = (parts[0] << 16) | (parts[1] << 8) | parts[2]
for k, v in {
    'AU_VERSION_INT': str(au_ver),
    'NAME_XML': escape(name),
    'VENDOR_XML': escape(vendor),
    'ID_XML': escape(bundle_id),
    'VERSION_XML': escape(ver),
    'MANUFACTURER_XML': escape(mfg),
    'SUBTYPE_XML': escape(sub),
    'TYPE_XML': escape(au_type),
}.items():
    print(f"{k}={shlex.quote(v)}")
PY
)"

echo "==> Building Manifold AUv3: $VENDOR: $NAME ($TYPE $SUBTYPE $MANUFACTURER, arch=$arch)"

# 1. Build Rust staticlib (libmanifold_auv3.a) for each target slice (or use prebuilt standalone staticlib)
combined_lib="$out_dir/libmanifold_auv3.a"
if [[ -n "$prebuilt_staticlib" ]]; then
  cp "$prebuilt_staticlib" "$combined_lib"
else
  static_libs=()
  feature_args=()
  if [[ "$use_webview" == "1" ]]; then
    feature_args=(--features webview-editor)
  fi
  for triple in "${triples[@]}"; do
    echo "  -> cargo build --release -p manifold-auv3 ${feature_args[*]} --target $triple"
    if [[ -n "$manifest" ]]; then
      MANIFOLD_EXPORT_CONFIG="$manifest" cargo build --release -p manifold-auv3 "${feature_args[@]}" --target "$triple"
    else
      cargo build --release -p manifold-auv3 "${feature_args[@]}" --target "$triple"
    fi
    static_libs+=("$project_root/target/$triple/release/libmanifold_auv3.a")
  done

  if [[ ${#static_libs[@]} -gt 1 ]]; then
    lipo -create "${static_libs[@]}" -output "$combined_lib"
  else
    cp "${static_libs[0]}" "$combined_lib"
  fi
fi

# 2. Bundle structure: <SAFE_NAME>.app/Contents/PlugIns/<SAFE_NAME>AU.appex
app_bundle="$out_dir/${SAFE_NAME}.app"
appex_bundle="$app_bundle/Contents/PlugIns/${SAFE_NAME}AU.appex"
rm -rf "$app_bundle"
mkdir -p "$app_bundle/Contents/MacOS"
mkdir -p "$appex_bundle/Contents/MacOS"

macos_src="${macos_src_override:-$project_root/crates/manifold-auv3/macos}"
inc_dir="${inc_dir_override:-$project_root/crates/manifold-auv3/include}"

# 3. Compile container Host .app binary
echo "  -> Compiling container app (${SAFE_NAME}.app)"
clang++ -std=c++17 -fobjc-arc -O2 "${clang_archs[@]}" \
  -mmacosx-version-min=12.0 \
  "$macos_src/HostAppMain.mm" \
  -framework AppKit -framework Foundation \
  -o "$app_bundle/Contents/MacOS/${SAFE_NAME}"

cat > "$app_bundle/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleExecutable</key><string>${SAFE_NAME}</string>
  <key>CFBundleIdentifier</key><string>${ID_XML}.app</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>${NAME_XML}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${VERSION_XML}</string>
  <key>CFBundleVersion</key><string>${VERSION_XML}</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF

# 4. Compile AUv3 App Extension (.appex) linking libmanifold_auv3.a + NSExtensionMain
echo "  -> Compiling AUv3 App Extension (${SAFE_NAME}AU.appex)"
clang++ -std=c++17 -fobjc-arc -fapplication-extension -O2 "${clang_archs[@]}" \
  -mmacosx-version-min=12.0 \
  -I"$inc_dir" -I"$macos_src" \
  "$macos_src/ManifoldAUAudioUnit.mm" \
  "$macos_src/ManifoldAUViewController.mm" \
  "$combined_lib" \
  -e _NSExtensionMain \
  -framework Foundation \
  -framework AppKit \
  -framework CoreGraphics \
  -framework AudioToolbox \
  -framework AVFoundation \
  -framework CoreAudio \
  -framework CoreAudioKit \
  -framework CoreMIDI \
  -framework WebKit \
  -liconv \
  -o "$appex_bundle/Contents/MacOS/${SAFE_NAME}AU"

if [[ -n "$assets_dir" && -d "$assets_dir" ]]; then
  mkdir -p "$appex_bundle/Contents/Resources/assets"
  cp -R "$assets_dir"/. "$appex_bundle/Contents/Resources/assets/"
fi

cat > "$appex_bundle/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleDisplayName</key><string>${NAME_XML}</string>
  <key>CFBundleExecutable</key><string>${SAFE_NAME}AU</string>
  <key>CFBundleIdentifier</key><string>${ID_XML}.app.auv3</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>${NAME_XML}</string>
  <key>CFBundlePackageType</key><string>XPC!</string>
  <key>CFBundleShortVersionString</key><string>${VERSION_XML}</string>
  <key>CFBundleVersion</key><string>${VERSION_XML}</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSExtension</key>
  <dict>
    <key>NSExtensionAttributes</key>
    <dict>
      <key>AudioComponents</key>
      <array>
        <dict>
          <key>description</key><string>${NAME_XML}</string>
          <key>factoryFunction</key><string>ManifoldAUViewController</string>
          <key>manufacturer</key><string>${MANUFACTURER_XML}</string>
          <key>name</key><string>${VENDOR_XML}: ${NAME_XML}</string>
          <key>sandboxSafe</key><true/>
          <key>subtype</key><string>${SUBTYPE_XML}</string>
          <key>tags</key>
          <array>
            <string>$( [[ "$TYPE" == "aumu" ]] && echo "Synthesizer" || echo "Effects" )</string>
          </array>
          <key>type</key><string>${TYPE_XML}</string>
          <key>version</key><integer>${AU_VERSION_INT}</integer>
        </dict>
      </array>
    </dict>
    <key>NSExtensionPointIdentifier</key><string>com.apple.AudioUnit-UI</string>
    <key>NSExtensionPrincipalClass</key><string>ManifoldAUViewController</string>
  </dict>
</dict>
</plist>
EOF

# 5. Ad-hoc sign extension + container app with App Sandbox entitlement (required by macOS AUv3)
entitlements_plist="$out_dir/auv3.entitlements"
cat > "$entitlements_plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>com.apple.security.app-sandbox</key><true/>
</dict>
</plist>
EOF

echo "  -> Ad-hoc signing .appex and .app (App Sandbox enabled)"
codesign --force --entitlements "$entitlements_plist" --sign - "$appex_bundle"
codesign --force --entitlements "$entitlements_plist" --sign - "$app_bundle"

echo ""
echo "AUv3 built: $app_bundle"
echo "  Extension: $appex_bundle"
echo "  Component: $TYPE $SUBTYPE $MANUFACTURER ($VENDOR: $NAME)"

if [[ "$do_register" == "1" ]]; then
  echo "  -> Registering bundle with LaunchServices + pluginkit"
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f -R "$app_bundle" || true
  pluginkit -a "$appex_bundle"
  pluginkit -e use -i "${ID}.app.auv3" || true
  killall -9 AudioComponentRegistrar 2>/dev/null || true
  sleep 2
fi

if [[ "$do_validate" == "1" ]]; then
  echo "  -> Validating with auval -v $TYPE $SUBTYPE $MANUFACTURER"
  auval -v "$TYPE" "$SUBTYPE" "$MANUFACTURER"
fi
