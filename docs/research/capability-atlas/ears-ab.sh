#!/bin/sh
# Is the missing front/back distinction explained by the branch selection?
# Remove just the two elevation cases in a disposable source copy. This also
# loses vertical cues and is deliberately NOT a proposed production fix.
set -eu
dir=$(CDPATH='' cd "$(dirname "$0")" && pwd)
root=$(CDPATH='' cd "$dir/../../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fx=crates/manifold-pack-spatial/src
mkdir -p "$tmp/docs/research/test" "$tmp/$fx"
cp "$dir/ears.rs" "$tmp/docs/research/test/"
cp "$root/$fx/foa_encoder.rs" "$tmp/$fx/"
for run in reference ablation; do
  echo "$run"
  if [ "$run" = reference ]; then
    cp "$root/$fx/foa_binaural.rs" "$tmp/$fx/"
  else
    python3 - "$root/$fx/foa_binaural.rs" "$tmp/$fx/foa_binaural.rs" <<'PY'
from pathlib import Path
import sys
s=Path(sys.argv[1]).read_text()
a=s.index("if dz > 0.4 {")
b=s.index("if dx < 0.0 {",a)
Path(sys.argv[2]).write_text(s[:a]+s[b:])
PY
  fi
  rustc --edition 2024 -O "$tmp/docs/research/test/ears.rs" -o "$tmp/run"
  "$tmp/run" > "$tmp/log"
  grep 'pair' "$tmp/log"
done
