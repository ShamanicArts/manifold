#!/bin/sh
# Install the Manifold CLI (`manifold`) from the official GitHub Release tarball.
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/ShamanicArts/manifold/main/install.sh | sh
#
# Optional environment variables:
#   MANIFOLD_VERSION      Release version to install (default: latest)
#   MANIFOLD_INSTALL_DIR  Where package files live (default: ~/.local/share/manifold)
#   MANIFOLD_BIN_DIR      Where the `manifold` executable is placed (default: ~/.local/bin)
set -eu

REPO="ShamanicArts/manifold"
VERSION="${MANIFOLD_VERSION:-latest}"
INSTALL_DIR="${MANIFOLD_INSTALL_DIR:-$HOME/.local/share/manifold}"
BIN_DIR="${MANIFOLD_BIN_DIR:-$HOME/.local/bin}"

need_cmd() {
  if ! command -v "$1" >/dev/null 2>&1; then
    printf 'manifold install: missing required command: %s\n' "$1" >&2
    exit 1
  fi
}

need_cmd curl
need_cmd tar

if command -v sha256sum >/dev/null 2>&1; then
  SHA256_CMD="sha256sum"
elif command -v shasum >/dev/null 2>&1; then
  SHA256_CMD="shasum"
else
  printf 'manifold install: missing required command: sha256sum (or shasum)\n' >&2
  exit 1
fi

if [ "$VERSION" = "latest" ]; then
  URL="https://github.com/$REPO/releases/latest/download/manifold.tgz"
  SUMS_URL="https://github.com/$REPO/releases/latest/download/SHA256SUMS.txt"
  ASSET_NAME="manifold.tgz"
else
  VER_CLEAN="${VERSION#v}"
  ASSET_NAME="shamanicarts-manifold-$VER_CLEAN.tgz"
  URL="https://github.com/$REPO/releases/download/v$VER_CLEAN/$ASSET_NAME"
  SUMS_URL="https://github.com/$REPO/releases/download/v$VER_CLEAN/SHA256SUMS.txt"
fi

PARENT_DIR="$(dirname "$INSTALL_DIR")"
mkdir -p "$PARENT_DIR" "$BIN_DIR"

STAGE_DIR="$PARENT_DIR/.manifold-install-$$"
cleanup() {
  rm -rf "$STAGE_DIR"
}
trap cleanup EXIT INT TERM

mkdir -p "$STAGE_DIR"
TARBALL="$STAGE_DIR/manifold.tgz"

SUMS_FILE="$STAGE_DIR/SHA256SUMS.txt"
printf 'Downloading Manifold (%s)...\n' "$VERSION"
curl -fsSL "$URL" -o "$TARBALL"
SUMS_STATUS="$(curl -sSL -w '%{http_code}' -o "$SUMS_FILE" "$SUMS_URL" || printf '000')"

if [ "$SUMS_STATUS" = "200" ]; then
  EXPECTED_SHA="$(awk -v name="$ASSET_NAME" '$2 == name || $2 == "*" name { print tolower($1); exit }' "$SUMS_FILE")"
  if [ -z "$EXPECTED_SHA" ]; then
    printf 'manifold install: SHA256SUMS.txt has no entry for %s\n' "$ASSET_NAME" >&2
    exit 1
  fi

  if [ "$SHA256_CMD" = "sha256sum" ]; then
    ACTUAL_SHA="$(sha256sum "$TARBALL" | awk '{ print tolower($1) }')"
  else
    ACTUAL_SHA="$(shasum -a 256 "$TARBALL" | awk '{ print tolower($1) }')"
  fi

  if [ "$ACTUAL_SHA" != "$EXPECTED_SHA" ]; then
    printf 'manifold install: SHA-256 checksum mismatch for %s\n' "$ASSET_NAME" >&2
    printf '  expected: %s\n' "$EXPECTED_SHA" >&2
    printf '  actual:   %s\n' "$ACTUAL_SHA" >&2
    exit 1
  fi
elif [ "$SUMS_STATUS" = "404" ] && [ "${MANIFOLD_REQUIRE_CHECKSUM:-0}" != "1" ]; then
  printf 'manifold install: warning: %s not available for %s; skipping SHA-256 verification\n' "$SUMS_URL" "$VERSION" >&2
else
  printf 'manifold install: failed to fetch %s (HTTP %s)\n' "$SUMS_URL" "$SUMS_STATUS" >&2
  exit 1
fi

tar -xzf "$TARBALL" -C "$STAGE_DIR"
if [ ! -f "$STAGE_DIR/package/cli.js" ]; then
  printf 'manifold install: downloaded archive is missing package/cli.js\n' >&2
  exit 1
fi

rm -rf "$INSTALL_DIR"
mv "$STAGE_DIR/package" "$INSTALL_DIR"

cat >"$BIN_DIR/manifold" <<EOF
#!/bin/sh
set -eu
if [ -f "./node_modules/@shamanicarts/manifold/cli.js" ]; then
  exec node "./node_modules/@shamanicarts/manifold/cli.js" "\$@"
fi
exec node "$INSTALL_DIR/cli.js" "\$@"
EOF
chmod +x "$BIN_DIR/manifold"

if command -v node >/dev/null 2>&1; then
  INSTALLED="$("$BIN_DIR/manifold" --version 2>/dev/null || printf 'manifold')"
  printf 'Installed %s -> %s/manifold\n' "$INSTALLED" "$BIN_DIR"
else
  printf 'Installed Manifold to %s/manifold\n' "$BIN_DIR"
  printf 'Note: Node.js (>= 20) is required to run `manifold`.\n' >&2
fi

case ":${PATH:-}:" in
  *":$BIN_DIR:"*) ;;
  *)
    printf '\nAdd %s to your PATH to run `manifold` from anywhere:\n' "$BIN_DIR"
    printf '  export PATH="%s:$PATH"\n' "$BIN_DIR"
    ;;
esac
