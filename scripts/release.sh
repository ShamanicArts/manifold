#!/usr/bin/env bash
set -euo pipefail

# One-command release helper for Manifold.
#
# Usage:
#   ./scripts/release.sh js               # Bump JS/CLI/JSR patch only (no crates.io publish)
#   ./scripts/release.sh patch            # Bump BOTH Rust crates + JS/CLI/JSR patch
#   ./scripts/release.sh minor            # Bump BOTH Rust crates + JS/CLI/JSR minor
#   ./scripts/release.sh 0.3.0            # Bump BOTH Rust crates + JS/CLI/JSR to 0.3.0
#   ./scripts/release.sh js 0.2.33        # Bump JS/CLI/JSR only to 0.2.33
#
# Add --push to commit with jj, move main, tag vX.Y.Z, and push main + tag so
# GitHub Actions runs CI first and then publishes JSR + GitHub Release + crates.io.

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

DO_PUSH=0
JS_ONLY=0
TARGET=""

for arg in "$@"; do
  case "$arg" in
    --push) DO_PUSH=1 ;;
    js|--js-only) JS_ONLY=1 ;;
    -h|--help)
      sed -n '3,16p' "$0"
      exit 0
      ;;
    *)
      if [ -n "$TARGET" ]; then
        echo "Unexpected argument: $arg" >&2
        exit 2
      fi
      TARGET="$arg"
      ;;
  esac
done

if [ -z "$TARGET" ]; then
  if [ "$JS_ONLY" -eq 1 ]; then
    TARGET="patch"
  else
    sed -n '3,16p' "$0" >&2
    exit 2
  fi
fi

read -r CUR_JS CUR_CRATES NEXT_JS NEXT_CRATES < <(python3 - "$JS_ONLY" "$TARGET" <<'PY'
import json, pathlib, re, sys, tomllib

js_only = sys.argv[1] == "1"
target = sys.argv[2]

pkg = json.loads(pathlib.Path("packages/manifold/package.json").read_text("utf-8"))
cargo = tomllib.loads(pathlib.Path("Cargo.toml").read_text("utf-8"))
cur_js = pkg["version"]
cur_crates = cargo["workspace"]["package"]["version"]

def bump(ver, kind):
    parts = [int(x) for x in ver.split(".")]
    if len(parts) != 3:
        raise SystemExit(f"Unsupported semver: {ver}")
    if kind == "patch":
        return f"{parts[0]}.{parts[1]}.{parts[2] + 1}"
    if kind == "minor":
        return f"{parts[0]}.{parts[1] + 1}.0"
    if kind == "major":
        return f"{parts[0] + 1}.0.0"
    if re.fullmatch(r"\d+\.\d+\.\d+", kind):
        return kind
    raise SystemExit(f"Invalid release target: {kind}")

next_js = bump(cur_js, target)
next_crates = cur_crates if js_only else next_js
print(cur_js, cur_crates, next_js, next_crates)
PY
)

echo "==> Release plan:"
echo "    JS / JSR / Tag: ${CUR_JS} -> ${NEXT_JS} (tag v${NEXT_JS})"
if [ "$JS_ONLY" -eq 1 ]; then
  echo "    Rust crates:    ${CUR_CRATES} (unchanged — crates.io publish will be skipped)"
else
  echo "    Rust crates:    ${CUR_CRATES} -> ${NEXT_CRATES} (all 28 crates via CI parallel waves)"
fi

python3 - "$CUR_JS" "$CUR_CRATES" "$NEXT_JS" "$NEXT_CRATES" "$JS_ONLY" <<'PY'
import json, pathlib, sys

cur_js, cur_crates, next_js, next_crates, js_only = sys.argv[1:6]
js_only = js_only == "1"

# Update packages/manifold/package.json
pkg_path = pathlib.Path("packages/manifold/package.json")
pkg = json.loads(pkg_path.read_text("utf-8"))
pkg["version"] = next_js
pkg["manifoldCratesVersion"] = next_crates
pkg_path.write_text(json.dumps(pkg, indent=2) + "\n", encoding="utf-8")

# Update packages/manifold/jsr.json
jsr_path = pathlib.Path("packages/manifold/jsr.json")
jsr = json.loads(jsr_path.read_text("utf-8"))
jsr["version"] = next_js
jsr_path.write_text(json.dumps(jsr, indent=2) + "\n", encoding="utf-8")

# Update web/package.json
web_pkg_path = pathlib.Path("web/package.json")
web_pkg = json.loads(web_pkg_path.read_text("utf-8"))
web_pkg["version"] = next_js
web_pkg_path.write_text(json.dumps(web_pkg, indent=2) + "\n", encoding="utf-8")

if not js_only:
    cargo_files = [
        pathlib.Path("Cargo.toml"),
        *sorted(pathlib.Path("crates").glob("*/Cargo.toml")),
        pathlib.Path("sdk/blood/manifold_node/package.blood"),
        pathlib.Path("packages/manifold/runtime/blood-sdk/package.blood"),
        pathlib.Path("verify/blood/package.blood"),
    ]
    for p in cargo_files:
        if not p.exists():
            continue
        old = p.read_text("utf-8")
        new = old.replace(cur_crates, next_crates)
        if new != old:
            p.write_text(new, encoding="utf-8")
PY

npm --prefix web install --package-lock-only >/dev/null
if [ "$JS_ONLY" -eq 0 ]; then
  cargo metadata --format-version 1 >/dev/null 2>&1 \
    || cargo +1.100.1 metadata --format-version 1 >/dev/null 2>&1 \
    || cargo +1.99.1 metadata --format-version 1 >/dev/null
fi

echo "==> Updating CHANGELOG.md for v${NEXT_JS}"
CHANGELOG_ARGS=(--release "${NEXT_JS}" --crates-version "${NEXT_CRATES}" --write CHANGELOG.md)
if [ "$JS_ONLY" -eq 1 ]; then
  CHANGELOG_ARGS+=(--js-only)
fi
node scripts/generate-changelog.mjs "${CHANGELOG_ARGS[@]}"

echo "==> Checking SKILL.md parity & formatting"
diff -u skills/manifold/SKILL.md packages/manifold/SKILL.md
diff -ru skills/manifold/references packages/manifold/references
npm --prefix web run format:check >/dev/null

if [ "$DO_PUSH" -eq 0 ]; then
  echo ""
  echo "Version files updated for v${NEXT_JS}. Review with 'jj diff', then run:"
  echo "  jj describe -m \"release: v${NEXT_JS}\""
  echo "  jj bookmark set main -r @"
  echo "  jj git push --bookmark main"
  echo "  git tag -a v${NEXT_JS} -m \"Release v${NEXT_JS}\" \$(jj log -r main --no-graph -T 'commit_id')"
  echo "  git push origin v${NEXT_JS}"
  echo "  jj new main"
  echo "(Or re-run with --push to do all of that automatically.)"
  exit 0
fi

MSG="release: v${NEXT_JS}"
if [ "$JS_ONLY" -eq 1 ]; then
  MSG="release: v${NEXT_JS} (JS/CLI, crates pinned at ${NEXT_CRATES})"
fi

jj describe -m "$MSG"
jj bookmark set main -r @
jj git push --bookmark main
REV_SHA="$(jj log -r main --no-graph -T 'commit_id')"
git tag -a "v${NEXT_JS}" -m "Release v${NEXT_JS}" "$REV_SHA"
git push origin "v${NEXT_JS}"
jj new main

echo ""
echo "Pushed main + tag v${NEXT_JS}. GitHub Actions will run full CI first, then publish JSR + GitHub Release + crates.io automatically."
