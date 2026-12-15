#!/usr/bin/env bash
# Fails unless every package in the repo has version $1 (default: Cargo.toml's).
set -euo pipefail
cd "$(dirname "$0")/.."
want="${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}"
fail=0
check() { # file, found
  if [ "$2" != "$want" ]; then echo "::error file=$1::version $2, expected $want"; fail=1; fi
}
check Cargo.toml "$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
while read -r dep; do
  check "Cargo.toml ($dep)" "$(sed -n "s/^$dep = { path = \"[^\"]*\", version = \"\(.*\)\" }/\1/p" Cargo.toml)"
done < <(sed -n 's/^\(testarena-[a-z]*\) = { path.*/\1/p' Cargo.toml)
check apps/desktop/src-tauri/Cargo.toml "$(sed -n 's/^version = "\(.*\)"/\1/p' apps/desktop/src-tauri/Cargo.toml | head -1)"
for f in apps/desktop/package.json apps/desktop/src-tauri/tauri.conf.json driver/package.json packaging/npm/package.json; do
  check "$f" "$(node -p "require('./$f').version")"
done
[ "$fail" -eq 0 ] && echo "all versions are $want"
exit "$fail"
