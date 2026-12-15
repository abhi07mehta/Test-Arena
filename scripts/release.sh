#!/usr/bin/env bash
# Prepares release $1 (e.g. 0.1.0 or 0.1.0-rc.1) on a branch:
#   - sets the version in every package (scripts/check-versions.sh lists them)
#   - turns CHANGELOG.md's "Unreleased" section into "[$1] - <date>"
#   - refreshes the lockfiles and commits
# It never tags or pushes. After the PR merges, tag the merge commit:
#   git tag -a v$1 -m "Test-Arena v$1" <sha> && git push origin v$1
set -euo pipefail
v="${1:?usage: scripts/release.sh <version>}"
[[ "$v" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]] || { echo "not a semver version: $v" >&2; exit 2; }
cd "$(dirname "$0")/.."
[ -z "$(git status --porcelain --untracked-files=no)" ] || { echo "commit or stash your changes first" >&2; exit 2; }
grep -q '^## \[Unreleased\]' CHANGELOG.md || { echo "CHANGELOG.md has no [Unreleased] section" >&2; exit 2; }

sed -i.bak -E "0,/^version = \".*\"/s//version = \"$v\"/" Cargo.toml apps/desktop/src-tauri/Cargo.toml
# Internal crates depend on each other by path and exact version.
sed -i.bak -E "s#^(testarena-[a-z]+ = \{ path = \"crates/[a-z-]+\", version = )\"[^\"]*\"#\1\"$v\"#" Cargo.toml
rm -f Cargo.toml.bak apps/desktop/src-tauri/Cargo.toml.bak
for f in apps/desktop/package.json apps/desktop/src-tauri/tauri.conf.json driver/package.json packaging/npm/package.json; do
  node -e '
    const fs = require("fs"); const [f, v] = process.argv.slice(1);
    const j = JSON.parse(fs.readFileSync(f, "utf8")); j.version = v;
    fs.writeFileSync(f, JSON.stringify(j, null, 2) + "\n");' "$f" "$v"
done
(cd driver && npm install --package-lock-only --no-audit --no-fund >/dev/null)
(cd apps/desktop && npm install --package-lock-only --no-audit --no-fund >/dev/null)
cargo update --workspace --offline >/dev/null 2>&1 || cargo update --workspace >/dev/null
(cd apps/desktop/src-tauri && (cargo update -p testarena-desktop --offline >/dev/null 2>&1 || cargo update -p testarena-desktop >/dev/null))

today="$(date -u +%Y-%m-%d)"
awk -v v="$v" -v d="$today" '
  /^## \[Unreleased\]/ && !done { print; print ""; print "## [" v "] - " d; done = 1; next }
  { print }
' CHANGELOG.md > CHANGELOG.md.new && mv CHANGELOG.md.new CHANGELOG.md

scripts/check-versions.sh "$v"
git add -A Cargo.toml Cargo.lock apps/desktop driver/package.json driver/package-lock.json packaging/npm/package.json CHANGELOG.md
git commit -q -m "Release v$v"
echo "Committed \"Release v$v\". Open a PR; after it merges, tag the merge commit:"
echo "  git tag -a v$v -m \"Test-Arena v$v\" <merge-sha> && git push origin v$v"
