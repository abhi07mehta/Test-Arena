#!/usr/bin/env bash
# Local CI gate: runs every check GitHub CI runs on Linux, on this machine,
# and (with --report) records the result on the PR (a "local-ci" commit status,
# or a "Local CI" section in the PR description when statuses are refused) so a PR
# can be merged without spending GitHub Actions minutes.
#
# Usage:
#   scripts/ci-local.sh                 # run all stages
#   scripts/ci-local.sh rust driver     # run only some stages
#   scripts/ci-local.sh --report        # run all, then post the commit status
#   scripts/ci-local.sh --list          # list stages
#
# Stages: rust desktop driver e2e deny package
# Browsers: uses whatever Playwright browsers are installed; set
# TEST_ENGINES=chromium,firefox,webkit to require more than chromium.
# Exit code: 0 when every stage passed, 1 otherwise.
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

ALL_STAGES=(rust desktop driver e2e deny package)
REPORT=0
STAGES=()
for arg in "$@"; do
  case "$arg" in
    --report) REPORT=1 ;;
    --list) printf '%s\n' "${ALL_STAGES[@]}"; exit 0 ;;
    -h|--help) sed -n '2,16p' "$0"; exit 0 ;;
    *) STAGES+=("$arg") ;;
  esac
done
[ ${#STAGES[@]} -eq 0 ] && STAGES=("${ALL_STAGES[@]}")

if [ "$REPORT" -eq 1 ]; then
  if [ ${#STAGES[@]} -ne ${#ALL_STAGES[@]} ]; then
    echo "--report needs every stage; drop the stage names" >&2; exit 2
  fi
  if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
    echo "--report needs a clean worktree: the status is posted for HEAD" >&2; exit 2
  fi
  # Check exactly what is committed: run in a fresh checkout of HEAD, so
  # untracked or ignored local files (lockfiles, build output) cannot hide a
  # problem. The Cargo target folder is shared to keep builds incremental.
  if [ -z "${CI_LOCAL_CHECKOUT:-}" ]; then
    checkout="$(mktemp -d)/checkout"
    git worktree add -q --detach "$checkout" HEAD || exit 2
    CI_LOCAL_CHECKOUT=1 CI_LOCAL_BRANCH="$(git rev-parse --abbrev-ref HEAD)" \
      CI_LOCAL_LOG_DIR="$ROOT/target/ci-local" CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}" \
      "$checkout/scripts/ci-local.sh" "$@"
    code=$?
    git worktree remove --force "$checkout"
    exit "$code"
  fi
fi
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"

LOG_DIR="${CI_LOCAL_LOG_DIR:-$ROOT/target/ci-local}"
mkdir -p "$LOG_DIR"
export CARGO_TERM_COLOR="${CARGO_TERM_COLOR:-never}"
TEST_ENGINES="${TEST_ENGINES:-chromium}"
export TEST_ENGINES

stage_rust() {
  cargo fmt --all --check &&
  cargo clippy --workspace --all-targets -- -D warnings &&
  cargo test --workspace
}

stage_desktop() {
  (cd apps/desktop && npm ci --no-audit --no-fund && npm run build && npm test --if-present) &&
  (cd apps/desktop/src-tauri &&
    cargo fmt --check &&
    cargo clippy --all-targets -- -D warnings &&
    cargo test)
}

stage_driver() {
  (cd driver && npm ci --no-audit --no-fund && npm run build && npm test)
}

stage_e2e() {
  local out port_log pid code
  out="$(mktemp -d)"
  port_log="$out/demo-app.log"
  cargo build -q -p testarena-cli || return 1
  [ -f driver/dist/index.js ] || (cd driver && npm ci --no-audit --no-fund && npm run build) || return 1
  if curl -sf http://localhost:3000/ >/dev/null 2>&1; then
    echo "port 3000 is already in use; stop that server first" >&2; return 1
  fi
  node demo-app/server.mjs >"$port_log" 2>&1 &
  pid=$!
  for _ in $(seq 1 30); do curl -sf http://localhost:3000/ >/dev/null && break; sleep 1; done
  TESTARENA_SECRET_DEMO_PASSWORD=correct-horse \
    "$TARGET_DIR/debug/test-arena" run demo-app/plans/e2e.yaml --out "$out/runs" --browsers "$TEST_ENGINES"
  code=$?
  kill "$pid" 2>/dev/null
  # The demo shop is full of bugs, so the run must report failures (exit 1).
  [ "$code" -eq 1 ] || { echo "expected exit code 1, got $code"; cat "$port_log"; return 1; }
  E2E_BROWSERS="$TEST_ENGINES" python3 demo-app/plans/e2e_check.py "$(ls -d "$out"/runs/*/ | tail -1)" correct-horse || return 1

  # The same plan played by two personas: one lane per browser and persona.
  node demo-app/server.mjs >"$port_log" 2>&1 &
  pid=$!
  for _ in $(seq 1 30); do curl -sf http://localhost:3000/ >/dev/null && break; sleep 1; done
  TESTARENA_SECRET_DEMO_PASSWORD=correct-horse \
    "$TARGET_DIR/debug/test-arena" run demo-app/plans/e2e.yaml --out "$out/persona-runs" \
    --browsers "$TEST_ENGINES" --personas impatient,error-prone
  code=$?
  kill "$pid" 2>/dev/null
  [ "$code" -eq 1 ] || { echo "personas: expected exit code 1, got $code"; cat "$port_log"; return 1; }
  E2E_BROWSERS="$TEST_ENGINES" E2E_PERSONAS=impatient,error-prone \
    python3 demo-app/plans/e2e_check.py "$(ls -d "$out"/persona-runs/*/ | tail -1)" correct-horse
}

stage_deny() {
  if ! command -v cargo-deny >/dev/null 2>&1; then
    echo "cargo-deny is not installed: cargo install --locked cargo-deny" >&2
    return 1
  fi
  cargo deny --all-features check &&
  (cd apps/desktop/src-tauri && cargo deny --all-features --config "$ROOT/deny.toml" check)
}

# Record the result for HEAD: a `local-ci` commit status when the token may
# write statuses, otherwise a "Local CI" section in the open PR's description.
post_result() {
  local sha repo state desc branch pr body section
  sha="$(git rev-parse HEAD)"
  repo="$(git config --get remote.origin.url | sed -E 's#(git@github.com:|https?://([^@/]*@)?github.com/|.*/git/)##; s#\.git$##')"
  state=success; [ "$FAILED" -eq 1 ] && state=failure
  desc="Linux, $TEST_ENGINES: ${SUMMARY% }"
  if gh api "repos/$repo/statuses/$sha" -f state="$state" -f context=local-ci \
       -f description="${desc:0:140}" >/dev/null 2>&1; then
    echo "posted local-ci=$state for $sha"; return 0
  fi
  branch="${CI_LOCAL_BRANCH:-$(git rev-parse --abbrev-ref HEAD)}"
  pr="$(gh api "repos/$repo/pulls?head=${repo%%/*}:$branch&state=open" --jq '.[0].number // empty')"
  if [ -z "$pr" ]; then
    echo "could not post a commit status, and $branch has no open PR" >&2; return 1
  fi
  section="<!-- local-ci -->
### Local CI: $([ "$state" = success ] && echo "✅ passed" || echo "❌ failed")
\`${sha:0:12}\` · $(date -u +%Y-%m-%dT%H:%MZ) · Linux · browsers: $TEST_ENGINES
$(for st in "${STAGES[@]}"; do echo "- $st: ${RESULT[$st]} (${SECS[$st]}s)"; done)
<!-- /local-ci -->"
  body="$(gh api "repos/$repo/pulls/$pr" --jq '.body // ""')"
  body="$(python3 -c 'import re,sys; b,s=sys.argv[1],sys.argv[2]; p=re.compile(r"<!-- local-ci -->.*?<!-- /local-ci -->",re.S); print(p.sub(lambda m:s,b) if p.search(b) else (b.rstrip()+"\n\n"+s))' "$body" "$section")"
  if gh api -X PATCH "repos/$repo/pulls/$pr" -f body="$body" >/dev/null; then
    echo "recorded local-ci=$state for $sha in PR #$pr"
  else
    echo "could not record the result on PR #$pr" >&2; return 1
  fi
}

# Release packaging from a local file:// "release": archive the host build like the release
# workflow, then install it with install.sh, the Homebrew formula generator and
# the npm wrapper (npm still fetches the driver's packages).
stage_package() {
  local target version tmp rel
  target="$(rustc -vV | sed -n 's/^host: //p')"
  version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
  tmp="$(mktemp -d)"
  rel="$tmp/releases/download/v$version"
  scripts/check-versions.sh "$version" &&
  scripts/changelog-section.sh Unreleased >/dev/null &&
  cargo build -q --release --locked -p testarena-cli --target "$target" &&
  (cd driver && { [ -f dist/index.js ] || { npm ci --no-audit --no-fund && npm run build; }; }) &&
  scripts/package-cli.sh "$version" "$tmp/dist" "$target" &&
  mkdir -p "$rel" && cp "$tmp/dist/test-arena-$version-$target.tar.gz" "$rel/" &&
  (cd "$rel" && sha256sum -- *.tar.gz > SHA256SUMS &&
    for t in aarch64-apple-darwin x86_64-apple-darwin aarch64-unknown-linux-gnu x86_64-unknown-linux-gnu; do
      grep -q "$t" SHA256SUMS || echo "0000000000000000000000000000000000000000000000000000000000000000  test-arena-$version-$t.tar.gz" >> SHA256SUMS
    done) &&
  scripts/homebrew-formula.sh "$version" "$rel/SHA256SUMS" > "$tmp/test-arena.rb" &&
  { ! command -v ruby >/dev/null || ruby -c "$tmp/test-arena.rb"; } &&
  HOME="$tmp/home" TEST_ARENA_BASE_URL="file://$tmp/releases" TEST_ARENA_VERSION="$version" \
    sh scripts/install.sh --browsers none &&
  "$tmp/home/.local/bin/test-arena" --version &&
  "$tmp/home/.local/bin/test-arena" doctor | grep -qE 'driver/dist/index\.js' &&
  (cd packaging/npm && npm test) &&
  TEST_ARENA_HOME="$tmp/npm-home" TEST_ARENA_BASE_URL="file://$tmp/releases" \
    node packaging/npm/bin/test-arena.js --version &&
  rm -rf "$tmp"
}

declare -A RESULT
declare -A SECS
FAILED=0
for stage in "${STAGES[@]}"; do
  if ! declare -F "stage_$stage" >/dev/null; then
    echo "unknown stage: $stage (stages: ${ALL_STAGES[*]})" >&2; exit 2
  fi
  log="$LOG_DIR/$stage.log"
  printf '==> %-8s ' "$stage"
  start=$(date +%s)
  if "stage_$stage" >"$log" 2>&1; then
    RESULT[$stage]=pass
  else
    RESULT[$stage]=FAIL
    FAILED=1
  fi
  SECS[$stage]=$(( $(date +%s) - start ))
  echo "${RESULT[$stage]} (${SECS[$stage]}s)  $log"
  if [ "${RESULT[$stage]}" = FAIL ]; then tail -25 "$log" | sed 's/^/    /'; fi
done

SUMMARY=""
for stage in "${STAGES[@]}"; do SUMMARY+="$stage:${RESULT[$stage]} "; done
echo
echo "local-ci: ${SUMMARY% }"

if [ "$REPORT" -eq 1 ]; then
  post_result || FAILED=1
fi
exit "$FAILED"
