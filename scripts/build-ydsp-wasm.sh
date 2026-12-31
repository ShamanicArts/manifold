#!/usr/bin/env bash
set -euo pipefail

# Opt-in build script for the standalone `manifold-ydsp.wasm` live-JIT pack
# (YUP `yup_dsp_jit` compiled via wasi-sdk 25 with Wasm SIMD128 and zero
# JavaScript calls on the audio thread via `__indirect_function_table` `call_indirect`).
#
# Never commits binary artifacts to Git; writes directly to:
#   packages/manifold/runtime/packs/manifold-ydsp.wasm (gitignored).

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PINNED_YUP_REPO="https://github.com/kunitoki/yup.git"
PINNED_YUP_REV="9397caf2e231b005dd5a1fa79bd426a089fd0f03"
PINNED_WASI_SDK_VER="25"
PINNED_WASI_SDK_TAG="wasi-sdk-25"
OUT_WASM="${1:-$ROOT/packages/manifold/runtime/packs/manifold-ydsp.wasm}"

WORK_DIR="${YDSP_WASM_BUILD_DIR:-${TMPDIR:-$ROOT/target}/manifold-ydsp-wasm-build}"
mkdir -p "$WORK_DIR"

# 1. Resolve WASI SDK
WASI_SDK="${WASI_SDK_PREFIX:-}"
if [[ -z "$WASI_SDK" ]]; then
  for candidate in "$HOME/wasi-sdk" "/opt/wasi-sdk" "$WORK_DIR/wasi-sdk"; do
    if [[ -x "$candidate/bin/clang++" ]]; then
      WASI_SDK="$candidate"
      break
    fi
  done
fi
if [[ -z "$WASI_SDK" ]]; then
  if [[ "${YDSP_AUTO_FETCH:-0}" == "1" ]]; then
    OS="$(uname -s)"
    ARCH="$(uname -m)"
    case "${OS}-${ARCH}" in
      Linux-x86_64)  TAR_NAME="wasi-sdk-${PINNED_WASI_SDK_VER}.0-x86_64-linux.tar.gz" ;;
      Linux-aarch64) TAR_NAME="wasi-sdk-${PINNED_WASI_SDK_VER}.0-arm64-linux.tar.gz" ;;
      Darwin-arm64)  TAR_NAME="wasi-sdk-${PINNED_WASI_SDK_VER}.0-arm64-macos.tar.gz" ;;
      Darwin-x86_64) TAR_NAME="wasi-sdk-${PINNED_WASI_SDK_VER}.0-x86_64-macos.tar.gz" ;;
      *) echo "Unsupported host ${OS}-${ARCH} for auto-fetching wasi-sdk" >&2; exit 1 ;;
    esac
    WASI_SDK="$WORK_DIR/wasi-sdk"
    mkdir -p "$WASI_SDK"
    echo "Fetching ${TAR_NAME} into ${WASI_SDK}..."
    curl -fsSL "https://github.com/WebAssembly/wasi-sdk/releases/download/${PINNED_WASI_SDK_TAG}/${TAR_NAME}" \
      | tar -xz --strip-components=1 -C "$WASI_SDK"
  else
    echo "Set WASI_SDK_PREFIX=/path/to/wasi-sdk (or YDSP_AUTO_FETCH=1 to download wasi-sdk-${PINNED_WASI_SDK_VER}.0)" >&2
    exit 1
  fi
fi

# 2. Resolve pinned kunitoki/yup source
YUP_DIR="${YDSP_SOURCE_DIR:-}"
if [[ -z "$YUP_DIR" ]]; then
  if [[ -f "$HOME/yup-src/modules/yup_dsp_jit/yup_dsp_jit.h" ]]; then
    YUP_DIR="$HOME/yup-src"
  elif [[ "${YDSP_AUTO_FETCH:-0}" == "1" ]]; then
    YUP_DIR="$WORK_DIR/yup-src"
    if [[ ! -f "$YUP_DIR/modules/yup_dsp_jit/yup_dsp_jit.h" ]]; then
      rm -rf "$YUP_DIR"
      git init -q "$YUP_DIR"
      git -C "$YUP_DIR" remote add origin "$PINNED_YUP_REPO"
      git -C "$YUP_DIR" fetch --depth 1 origin "$PINNED_YUP_REV"
      git -C "$YUP_DIR" checkout -q FETCH_HEAD
    fi
  else
    echo "Set YDSP_SOURCE_DIR=/path/to/kunitoki/yup (or YDSP_AUTO_FETCH=1 for pinned rev ${PINNED_YUP_REV})" >&2
    exit 1
  fi
fi

BUILD_DIR="$WORK_DIR/cmake-build"
GEN_ARGS=()
if command -v ninja >/dev/null 2>&1; then
  GEN_ARGS=(-G Ninja)
fi

cmake -S "$ROOT/crates/manifold-ydsp/wasm" -B "$BUILD_DIR" \
  "${GEN_ARGS[@]}" \
  -DCMAKE_TOOLCHAIN_FILE="$WASI_SDK/share/cmake/wasi-sdk-p1.cmake" \
  -DWASI_SDK_PREFIX="$WASI_SDK" \
  -DYDSP_SOURCE_DIR="$YUP_DIR" \
  -DCMAKE_BUILD_TYPE=Release

cmake --build "$BUILD_DIR" --parallel

mkdir -p "$(dirname "$OUT_WASM")"
cp "$BUILD_DIR/manifold-ydsp.wasm" "$OUT_WASM"
echo "Built $OUT_WASM ($(wc -c < "$OUT_WASM") bytes)"
