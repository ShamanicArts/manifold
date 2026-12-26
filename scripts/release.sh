#!/usr/bin/env bash
set -euo pipefail

# One-command release helper for Manifold.
#
# Usage:
#   ./scripts/release.sh nightly          # Cut a nightly prerelease (vX.Y.Z-nightly.YYYYMMDD.N; JSR + GitHub prerelease + shells, NO crates.io, NO CHANGELOG churn)
#   ./scripts/release.sh js               # Promote/bump stable JS/CLI/JSR patch only (no crates.io publish)
#   ./scripts/release.sh patch            # Promote/bump stable BOTH Rust crates + JS/CLI/JSR patch
#   ./scripts/release.sh minor            # Bump stable BOTH Rust crates + JS/CLI/JSR minor
#   ./scripts/release.sh 0.2.68           # Bump stable BOTH Rust crates + JS/CLI/JSR to 0.2.68
#   ./scripts/release.sh js 0.2.68        # Bump stable JS/CLI/JSR only to 0.2.68
#
# Add --push to commit with jj, move main, tag vX.Y.Z[-nightly...], and push main + tag so
# GitHub Actions runs CI first and then publishes automatically.
# Nightly prereleases never move GitHub 'latest', never match stable ^X.Y.Z JSR ranges,
# and never publish to crates.io.

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

DO_PUSH=0
JS_ONLY=0
NIGHTLY=0
TARGET=""

for arg in "$@"; do
  case "$arg" in
    --push) DO_PUSH=1 ;;
    js|--js-only) JS_ONLY=1 ;;
    nightly|--nightly) NIGHTLY=1; JS_ONLY=1 ;;
    -h|--help)
      sed -n '3,19p' "$0"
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
  if [ "$NIGHTLY" -eq 1 ]; then
    TARGET="nightly"
  elif [ "$JS_ONLY" -eq 1 ]; then
    TARGET="patch"
  else
    sed -n '3,19p' "$0" >&2
    exit 2
  fi
fi

read -r CUR_JS CUR_CRATES NEXT_JS NEXT_CRATES IS_PRERELEASE < <(python3 - "$JS_ONLY" "$NIGHTLY" "$TARGET" <<'PY'
import datetime, json, pathlib, re, sys, tomllib

js_only = sys.argv[1] == "1"
nightly = sys.argv[2] == "1"
target = sys.argv[3]

pkg = json.loads(pathlib.Path("packages/manifold/package.json").read_text("utf-8"))
cargo = tomllib.loads(pathlib.Path("Cargo.toml").read_text("utf-8"))
cur_js = pkg["version"]
cur_crates = cargo["workspace"]["package"]["version"]

SEMVER_RE = re.compile(r"^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$")

def parse_ver(ver):
    m = SEMVER_RE.fullmatch(ver)
    if not m:
        raise SystemExit(f"Unsupported semver: {ver}")
    return int(m.group(1)), int(m.group(2)), int(m.group(3)), m.group(4)

def bump_stable(ver, kind):
    maj, min_, pat, pre = parse_ver(ver)
    if kind == "patch":
        # Promoting from X.Y.Z-nightly... lands cleanly on X.Y.Z rather than skipping it.
        if pre is not None:
            return f"{maj}.{min_}.{pat}"
        return f"{maj}.{min_}.{pat + 1}"
    if kind == "minor":
        return f"{maj}.{min_ + 1}.0"
    if kind == "major":
        return f"{maj + 1}.0.0"
    if SEMVER_RE.fullmatch(kind):
        return kind
    raise SystemExit(f"Invalid release target: {kind}")

def bump_nightly(ver):
    maj, min_, pat, pre = parse_ver(ver)
    today = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%d")
    if pre is None:
        base = f"{maj}.{min_}.{pat + 1}"
        return f"{base}-nightly.{today}.1"
    base = f"{maj}.{min_}.{pat}"
    m = re.fullmatch(r"nightly\.(\d{8})\.(\d+)", pre)
    if m and m.group(1) == today:
        return f"{base}-nightly.{today}.{int(m.group(2)) + 1}"
    return f"{base}-nightly.{today}.1"

if nightly:
    if target == "nightly":
        next_js = bump_nightly(cur_js)
    else:
        if not SEMVER_RE.fullmatch(target) or "-" not in target:
            raise SystemExit(f"Nightly target must be a prerelease semver (e.g. 0.2.68-nightly.YYYYMMDD.1): {target}")
        next_js = target
    next_crates = cur_crates
    is_prerelease = 1
else:
    next_js = bump_stable(cur_js, target)
    is_prerelease = 1 if "-" in next_js else 0
    if is_prerelease and not js_only:
        raise SystemExit("Prerelease targets keep crates pinned (use './scripts/release.sh nightly' or 'js').")
    next_crates = cur_crates if js_only else next_js

print(cur_js, cur_crates, next_js, next_crates, is_prerelease)
PY
)

echo "==> Release plan:"
if [ "$IS_PRERELEASE" -eq 1 ]; then
  echo "    Channel:        NIGHTLY / PRERELEASE (never moves GitHub 'latest' or crates.io)"
else
  echo "    Channel:        STABLE"
fi
echo "    JS / JSR / Tag: ${CUR_JS} -> ${NEXT_JS} (tag v${NEXT_JS})"
if [ "$JS_ONLY" -eq 1 ]; then
  echo "    Rust crates:    ${CUR_CRATES} (pinned — crates.io publish will be skipped)"
else
  echo "    Rust crates:    ${CUR_CRATES} -> ${NEXT_CRATES} (all workspace crates via CI parallel waves)"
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

if [ "$IS_PRERELEASE" -eq 1 ]; then
  echo "==> Skipping CHANGELOG.md update for prerelease v${NEXT_JS} (ephemeral release notes generated in CI)"
else
  echo "==> Updating CHANGELOG.md for v${NEXT_JS}"
  CHANGELOG_ARGS=(--release "${NEXT_JS}" --crates-version "${NEXT_CRATES}" --write CHANGELOG.md)
  if [ "$JS_ONLY" -eq 1 ]; then
    CHANGELOG_ARGS+=(--js-only)
  fi
  node scripts/generate-changelog.mjs "${CHANGELOG_ARGS[@]}"
fi

echo "==> Checking SKILL.md parity & formatting"
diff -u skills/manifold/SKILL.md packages/manifold/SKILL.md
diff -ru skills/manifold/references packages/manifold/references
npm --prefix web run format:check >/dev/null

if [ "$DO_PUSH" -eq 0 ]; then
  echo ""
  echo "Version files updated for v${NEXT_JS}. Review with 'jj diff', then run:"
  if [ "$IS_PRERELEASE" -eq 1 ]; then
    echo "  jj describe -m \"release(nightly): v${NEXT_JS} (prerelease; crates pinned at ${NEXT_CRATES})\""
  else
    echo "  jj describe -m \"release: v${NEXT_JS}\""
  fi
  echo "  jj bookmark set main -r @"
  echo "  jj git push --bookmark main"
  echo "  git tag -a v${NEXT_JS} -m \"Release v${NEXT_JS}\" \$(jj log -r main --no-graph -T 'commit_id')"
  echo "  git push origin v${NEXT_JS}"
  echo "  jj new main"
  echo "(Or re-run with --push to do all of that automatically.)"
  exit 0
fi

if [ "$IS_PRERELEASE" -eq 1 ]; then
  MSG="release(nightly): v${NEXT_JS} (prerelease; crates pinned at ${NEXT_CRATES})"
elif [ "$JS_ONLY" -eq 1 ]; then
  MSG="release: v${NEXT_JS} (JS/CLI, crates pinned at ${NEXT_CRATES})"
else
  MSG="release: v${NEXT_JS}"
fi

jj describe -m "$MSG"
jj bookmark set main -r @
jj git push --bookmark main
REV_SHA="$(jj log -r main --no-graph -T 'commit_id')"
git tag -a "v${NEXT_JS}" -m "Release v${NEXT_JS}" "$REV_SHA"
git push origin "v${NEXT_JS}"
jj new main

echo ""
if [ "$IS_PRERELEASE" -eq 1 ]; then
  echo "Pushed main + nightly tag v${NEXT_JS}. GitHub Actions will run CI first, then publish JSR prerelease + GitHub Prerelease + prebuilt shells (skipping crates.io and keeping 'latest' on stable)."
else
  echo "Pushed main + tag v${NEXT_JS}. GitHub Actions will run full CI first, then publish JSR + GitHub Release + crates.io automatically."
fi
