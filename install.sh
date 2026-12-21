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

if [ "$VERSION" = "latest" ]; then
  URL="https://github.com/$REPO/releases/latest/download/manifold.tgz"
else
  VER_CLEAN="${VERSION#v}"
  URL="https://github.com/$REPO/releases/download/v$VER_CLEAN/shamanicarts-manifold-$VER_CLEAN.tgz"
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

printf 'Downloading Manifold (%s)...\n' "$VERSION"
curl -fsSL "$URL" -o "$TARBALL"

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
