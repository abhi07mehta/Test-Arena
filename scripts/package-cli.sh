#!/usr/bin/env bash
# Packs built CLI binaries with the built sidecar into release archives.
# Usage: scripts/package-cli.sh <version> <out-dir> <target>...
# Expects target/<target>/release/test-arena[.exe] (or under $CARGO_TARGET_DIR)
# and driver/dist.
# Writes <out-dir>/test-arena-<version>-<target>.(tar.gz|zip) and leaves the
# unpacked folder next to it for smoke tests.
set -euo pipefail
version="$1"; out="$2"; shift 2
root="$(cd "$(dirname "$0")/.." && pwd)"
mkdir -p "$out"
for target in "$@"; do
  name="test-arena-${version}-${target}"
  dir="$out/$name"
  rm -rf "$dir"; mkdir -p "$dir/driver"
  exe=test-arena; [[ "$target" == *windows* ]] && exe=test-arena.exe
  cp "${CARGO_TARGET_DIR:-$root/target}/$target/release/$exe" "$dir/"
  cp -r "$root/driver/dist" "$root/driver/package.json" "$root/driver/package-lock.json" "$dir/driver/"
  cp "$root/README.md" "$root/LICENSE-MIT" "$root/LICENSE-APACHE" "$root/CHANGELOG.md" "$dir/"
  cat > "$dir/INSTALL.txt" <<'TXT'
Test-Arena CLI

1. Install Node.js 20 or newer (https://nodejs.org).
2. In this folder, install the browser driver and browsers:
     cd driver
     npm ci --omit=dev
     npx playwright install chromium firefox webkit
     cd ..
3. Check the setup and write a first plan:
     ./test-arena doctor
     ./test-arena init my-plan.yaml

The CLI finds the driver next to itself, so you can put this folder
anywhere and add it to your PATH. Or use the installer, which does all of
this: https://github.com/abhi07mehta/Test-Arena#install
TXT
  (
    cd "$out"
    if [[ "$target" == *windows* ]]; then
      if command -v 7z >/dev/null; then 7z a -tzip "$name.zip" "$name" >/dev/null; else zip -qr "$name.zip" "$name"; fi
    else
      tar czf "$name.tar.gz" "$name"
    fi
  )
  echo "packed $name"
done
