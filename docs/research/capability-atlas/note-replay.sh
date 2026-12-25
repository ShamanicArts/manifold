#!/bin/sh
# Replay one upstream graph adapter test on both revisions. Linux headless.
set -eu
f=a1fb05911a9045396d9eed15ac13f086281a6d28
g=b699b01432f8dc74bb2249a2bbb22853bfd8e859
root=$(git rev-parse --show-toplevel)
cd "$root"
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
testfile=crates/manifold-clap/src/graph_tests.rs
filter=clap_typed_note_on_preserves_zero_tiny_ordinary_velocities_and_note_ids_distinct_from_midi1
# The only difference in this test file is the last test. Log the captured
# tuples before the first expectation so a product failure is observable.
git show "$g:$testfile" | sed '/assert_eq!(captured.len(), 5, "captured=/i\    println!("atlas-note {captured:?}");' > "$temp/test.rs"
test "$(grep -c 'atlas-note' "$temp/test.rs")" -eq 1
for rev in "$f" "$g"; do
  dir="$temp/$rev"
  mkdir "$dir"
  git archive "$rev" Cargo.lock Cargo.toml crates projects > "$temp/code.tar"
  tar -xf "$temp/code.tar" -C "$dir"
  cp "$temp/test.rs" "$dir/$testfile"
  status=0
  (cd "$dir" && cargo test --quiet --locked --offline -p manifold-clap --lib \
    --no-default-features --features all-packs,scripting,export-symbols "$filter" -- --nocapture) \
    > "$temp/output" 2>&1 || status=$?
  echo "$rev exit $status"
  if ! grep '^atlas-note' "$temp/output"; then
    tail -30 "$temp/output" >&2
    exit 1
  fi
  grep -E '^test result:|^  left:|^ right:' "$temp/output" | sed 's/; finished in.*$//'
  if [ "$rev" = "$g" ]; then test "$status" -eq 0; else test "$status" -ne 0; fi
done
