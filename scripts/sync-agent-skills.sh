#!/usr/bin/env bash
# Vendors Addy Osmani's agent-skills (MIT) into .claude/ at a pinned commit.
# Usage: scripts/sync-agent-skills.sh [commit]
# Re-run with a newer commit to update; review the diff before committing.
set -euo pipefail

REPO="https://github.com/addyosmani/agent-skills.git"
COMMIT="${1:-57d90c8b288b6d87787e6451f24af6e095ef4488}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

git -C "$TMP" init -q
git -C "$TMP" remote add origin "$REPO"
git -C "$TMP" fetch -q --depth 1 origin "$COMMIT"
git -C "$TMP" checkout -q FETCH_HEAD
SRC="$TMP"

DEST="$ROOT/.claude"
rm -rf "$DEST/skills" "$DEST/agents" "$DEST/commands"
mkdir -p "$DEST/skills" "$DEST/agents" "$DEST/commands"

cp -R "$SRC"/skills/. "$DEST/skills/"
cp "$SRC"/agents/*.md "$DEST/agents/"
for f in "$SRC"/.claude/commands/*.md; do
  name="$(basename "$f")"
  # Claude Code has a built-in /review; keep Addy's five-axis review as /quality-review.
  [ "$name" = "review.md" ] && name="quality-review.md"
  # Vendored skills are project skills, not the plugin namespace.
  sed 's/agent-skills://g' "$f" > "$DEST/commands/$name"
done

cp "$SRC/LICENSE" "$DEST/skills/LICENSE-agent-skills"
cat > "$DEST/skills/VENDORED.md" <<MD
# Vendored: addyosmani/agent-skills

- Source: https://github.com/addyosmani/agent-skills
- Commit: \`$COMMIT\`
- License: MIT (see \`LICENSE-agent-skills\`), copyright (c) 2025 Addy Osmani

Do not edit these files by hand. Update with \`scripts/sync-agent-skills.sh <commit>\`.
Test-Arena's own skills, if any, live beside them with a \`ta-\` prefix.
MD
echo "Vendored agent-skills @ $COMMIT into $DEST"
