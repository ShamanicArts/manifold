#!/bin/sh
# Build the reference and a counterfactual with only the two coefficient ceilings lifted.
# Does not write to crates or replace shared build output.
set -eu
dir=$(CDPATH='' cd "$(dirname "$0")" && pwd)
root=$(CDPATH='' cd "$dir/../../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/docs/research/test" "$tmp/crates/manifold-pack-fx/src"
ln -s "$root/crates/manifold-node" "$tmp/crates/manifold-node"
fx=crates/manifold-pack-fx/src
for file in ring tank tail convolver fdn_tank compressor noise_gate; do
  cp "$root/$fx/$file.rs" "$tmp/$fx/"
done
src="$tmp/docs/research/test/decay.rs"
cp "$dir/decay.rs" "$src"
for run in reference experiment; do
  if [ "$run" = experiment ]; then
    for file in compressor noise_gate; do
      path="$tmp/$fx/$file.rs"
      grep -qF 'clamp(0.0001, 0.9999)' "$path" || exit 1
      sed 's/clamp(0\.0001, 0\.9999)/clamp(0.0001, 1.0)/' "$path" > "$path.tmp"
      mv "$path.tmp" "$path"
    done
  fi
  echo "$run"
  rustc --edition 2024 -O "$src" -o "$tmp/run"
  "$tmp/run"
done
