#!/bin/sh
# One isolated counterfactual. Only the disposable G copy is changed.
set -eu
g=b699b01432f8dc74bb2249a2bbb22853bfd8e859
here=$(cd "$(dirname "$0")" && pwd)
cd "$(git rev-parse --show-toplevel)"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
git archive "$g" crates Cargo.lock Cargo.toml projects > "$tmp/input.tar"
cd "$tmp"
tar -xf input.tar
mkdir -p src
cp "$here/logic-probe.rs" src/main.rs
mv Cargo.toml workspace.toml
mkdir deps
mv crates projects deps/
mv workspace.toml deps/Cargo.toml
cp Cargo.lock deps/
cat >Cargo.toml <<'TOML'
[package]
name="atlas-periods"
version="0.1.0"
edition="2024"
[dependencies]
manifold-core={path="deps/crates/manifold-core",default-features=false}
TOML
cargo run --offline --release --quiet > before
python3 - <<'PY'
from pathlib import Path
p = Path("deps/crates/manifold-core/src/control_math.rs")
s = p.read_text()
for old, new in [
 ("let value = (self.position as f32).min(1.0);", "let value = (self.position as f32).clamp(0.0, 1.0);"),
 ("self.position = (self.position - 1.0).max(0.0);", "self.position -= 1.0;"),
]:
    assert s.count(old) == 1
    s = s.replace(old, new)
p.write_text(s)
PY
cargo run --offline --release --quiet > after
grep -v '^free run' before > one
grep -v '^free run' after > two
cmp one two
echo "All one-shot and glide log lines match."
grep '^free run' before after
