#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"
OUT="${1:-$ROOT/dist}"
mkdir -p "$OUT"

cd "$ROOT"

echo "==> blood test (enforces @budget(max_heap_allocs: 0, max_buffer_copies: 0))"
blood test

echo "==> wasm32 cdylib (--opt 3)"
blood build blood_tape_saturator.root --emit cdylib --target wasm32-unknown-unknown --opt 3 \
  -o "$OUT/blood_tape_saturator_o3.wasm"

echo "==> wasm32 cdylib (--opt z)"
blood build blood_tape_saturator.root --emit cdylib --target wasm32-unknown-unknown --opt z \
  -o "$OUT/blood_tape_saturator_oz.wasm"

echo "==> native cdylib (--opt 3)"
EXT="so"
if [[ "$(uname -s)" == "Darwin" ]]; then EXT="dylib"; fi
blood build blood_tape_saturator.root --emit cdylib --opt 3 \
  --emit-header "$OUT/blood_tape_saturator.h" \
  -o "$OUT/libblood_tape_saturator.$EXT"

echo "==> native staticlib (--opt 3, prefixed runtime)"
blood build blood_tape_saturator.root --emit staticlib --opt 3 \
  --rt-prefix manifold_tape_sat \
  --emit-header "$OUT/blood_tape_saturator_static.h" \
  -o "$OUT/libblood_tape_saturator.a"

ls -lh "$OUT"
