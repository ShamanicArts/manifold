#!/usr/bin/env bash
set -euo pipefail
root="$(cd "${1:?supply path to Manifold with PagedWarp::with_transients}" && pwd)"
here="$(cd "$(dirname "$0")" && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf -- "$tmp"' EXIT
out="${2:-$tmp/audio}"
mkdir "$out"
out="$(cd "$out" && pwd)"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$tmp/build}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-1}"

cargo build --locked --manifest-path "$root/Cargo.toml" -p manifold-stream --message-format=json-render-diagnostics > "$tmp/build.jsonl"
find_crate() {
  node --input-type=module - "$tmp/build.jsonl" "$1" <<'JS'
import { readFileSync } from 'node:fs';
const rows=readFileSync(process.argv[2],'utf8').trim().split('\n').map(x=>JSON.parse(x));
const files=rows.filter(x=>x.reason==='compiler-artifact'&&x.target.name===process.argv[3]).flatMap(x=>x.filenames).filter(x=>x.endsWith('.rlib'));
if(files.length!==1) throw Error('Expected a single rlib for '+process.argv[3]);
console.log(files[0]);
JS
}
stream="$(find_crate manifold_stream)"
node_crate="$(find_crate manifold_node)"
rustc --edition=2024 -L dependency="$(dirname "$stream")" -L dependency="$(dirname "$stream")/deps" --extern manifold_stream="$stream" --extern manifold_node="$node_crate" "$here/probe.rs" -o "$tmp/probe"
(cd "$out" && "$tmp/probe" > fixtures.txt 2> processing.log) || {
  tail -10 "$out/processing.log" >&2
  exit 1
}
node "$here/score.mjs" "$out" > "$tmp/results.json"
result="${REPORT_PATH:-$here/results.json}"
cp "$tmp/results.json" "$result"
printf 'Saved %s\n' "$result"
