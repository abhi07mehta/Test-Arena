#!/usr/bin/env bash
# Prints the CHANGELOG.md section for version $1 (used as release notes).
set -euo pipefail
cd "$(dirname "$0")/.."
notes="$(awk -v v="$1" '
  /^## \[/ { if (on) exit; on = index($0, "[" v "]") > 0; next }
  on { print }
' CHANGELOG.md)"
if [ -n "${notes//[[:space:]]/}" ]; then printf '%s\n' "$notes"; else echo "No changelog entry for $1; see CHANGELOG.md."; fi
