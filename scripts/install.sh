#!/bin/sh
# Test-Arena installer for macOS and Linux.
#
#   curl -fsSL https://raw.githubusercontent.com/abhi07mehta/Test-Arena/main/scripts/install.sh | sh
#
# Options (flags or environment variables):
#   --version X.Y.Z     TEST_ARENA_VERSION   version to install (default: latest release)
#   --dir PATH          TEST_ARENA_HOME      install folder (default: ~/.local/share/test-arena)
#   --bin-dir PATH      TEST_ARENA_BIN_DIR   where the `test-arena` link goes (default: ~/.local/bin)
#   --browsers LIST     TEST_ARENA_BROWSERS  browsers to install: chromium,firefox,webkit (default), or none
#
# It downloads the release archive for this OS and CPU, checks it against the
# release's SHA256SUMS, unpacks it, installs the driver's npm packages and the
# Playwright browsers, and links `test-arena` into the bin folder. Nothing runs
# as root. Re-run it to upgrade; uninstall by deleting the two folders.
set -eu

REPO="abhi07mehta/Test-Arena"
BASE_URL="${TEST_ARENA_BASE_URL:-https://github.com/$REPO/releases}"
VERSION="${TEST_ARENA_VERSION:-}"
HOME_DIR="${TEST_ARENA_HOME:-$HOME/.local/share/test-arena}"
BIN_DIR="${TEST_ARENA_BIN_DIR:-$HOME/.local/bin}"
BROWSERS="${TEST_ARENA_BROWSERS:-chromium,firefox,webkit}"

while [ $# -gt 0 ]; do
  case "$1" in
    --version) VERSION="$2"; shift 2 ;;
    --dir) HOME_DIR="$2"; shift 2 ;;
    --bin-dir) BIN_DIR="$2"; shift 2 ;;
    --browsers) BROWSERS="$2"; shift 2 ;;
    -h|--help) sed -n '2,19p' "$0"; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
done

say() { printf '%s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }
need() { command -v "$1" >/dev/null 2>&1 || die "$1 is required"; }

need curl
need tar
need uname

os="$(uname -s)"; arch="$(uname -m)"
case "$os" in
  Linux) os_part="unknown-linux-gnu" ;;
  Darwin) os_part="apple-darwin" ;;
  *) die "unsupported OS $os; on Windows use scripts/install.ps1" ;;
esac
case "$arch" in
  x86_64|amd64) arch_part="x86_64" ;;
  arm64|aarch64) arch_part="aarch64" ;;
  *) die "unsupported CPU $arch" ;;
esac
target="${arch_part}-${os_part}"

if [ -z "$VERSION" ]; then
  # The latest release page redirects to .../tag/vX.Y.Z.
  VERSION="$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$BASE_URL/latest" | sed -n 's#.*/tag/v##p')"
  [ -n "$VERSION" ] || die "could not find the latest release; pass --version"
fi
VERSION="${VERSION#v}"

archive="test-arena-${VERSION}-${target}.tar.gz"
url="$BASE_URL/download/v${VERSION}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT INT TERM

say "Installing Test-Arena ${VERSION} for ${target}"
curl -fsSL "$url/$archive" -o "$tmp/$archive" || die "download failed: $url/$archive"
curl -fsSL "$url/SHA256SUMS" -o "$tmp/SHA256SUMS" || die "download failed: $url/SHA256SUMS"

expected="$(awk -v f="$archive" '$2 == f || $2 == "*" f { print $1 }' "$tmp/SHA256SUMS")"
[ -n "$expected" ] || die "$archive is not listed in SHA256SUMS"
if command -v sha256sum >/dev/null 2>&1; then
  actual="$(sha256sum "$tmp/$archive" | awk '{print $1}')"
else
  actual="$(shasum -a 256 "$tmp/$archive" | awk '{print $1}')"
fi
[ "$expected" = "$actual" ] || die "checksum mismatch for $archive (expected $expected, got $actual)"
say "Checksum verified"

mkdir -p "$HOME_DIR" "$BIN_DIR"
tar xzf "$tmp/$archive" -C "$tmp"
dest="$HOME_DIR/$VERSION"
rm -rf "$dest"
mv "$tmp/test-arena-${VERSION}-${target}" "$dest"
ln -sfn "$dest" "$HOME_DIR/current"
ln -sf "$HOME_DIR/current/test-arena" "$BIN_DIR/test-arena"

if command -v node >/dev/null 2>&1 && command -v npm >/dev/null 2>&1; then
  major="$(node -p 'process.versions.node.split(".")[0]')"
  [ "$major" -ge 20 ] || say "warning: Node.js $major found; Test-Arena needs 20 or newer"
  say "Installing the browser driver"
  (cd "$dest/driver" && npm ci --omit=dev --no-audit --no-fund --loglevel=error)
  if [ "$BROWSERS" != none ]; then
    say "Installing browsers: $BROWSERS"
    (cd "$dest/driver" && npx --no-install playwright install $(echo "$BROWSERS" | tr ',' ' '))
  fi
else
  say "warning: Node.js 20+ is not installed. Install it (https://nodejs.org), then run:"
  say "  cd $dest/driver && npm ci --omit=dev && npx playwright install chromium firefox webkit"
fi

say ""
say "Installed: $BIN_DIR/test-arena -> $dest"
case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) say "Add $BIN_DIR to your PATH, e.g.: echo 'export PATH=\"$BIN_DIR:\$PATH\"' >> ~/.profile" ;;
esac
say "Next: test-arena doctor && test-arena init my-plan.yaml"
