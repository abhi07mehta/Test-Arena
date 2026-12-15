# Working on Test-Arena (instructions for Claude sessions)

Test-Arena is an open-source, local-first, AI-driven cross-browser testing tool. Read `docs/PRD.md` and `docs/ARCHITECTURE.md` before larger changes, and `docs/PROGRESS.md` for what's done and what's next.

## How autonomous sessions work

1. Read `docs/PROGRESS.md`. Take the **first unchecked item** in the current phase (or finish an item marked in progress).
2. Create a branch `auto/<short-slug>` from `main`.
3. Implement the item in small, reviewable commits. Add tests for every behaviour change.
4. Push the branch and open a PR. GraphQL (`gh pr create`) is blocked in cloud sessions; use REST:
   `gh api repos/abhi07mehta/Test-Arena/pulls -f title='…' -f head='auto/<slug>' -f base=main -f body='…'`
5. Gate the PR locally, not on GitHub Actions (minutes are scarce): with a clean worktree on the PR's head commit run
   `scripts/ci-local.sh --report`. It runs fmt, clippy, tests, the driver and desktop builds, the demo-shop E2E (Chromium)
   and `cargo deny`, then records the result on the PR (a `local-ci` status, or a "Local CI" section in the PR description;
   the cloud proxy refuses statuses). Merge only when that result is a pass for the head commit:
   `gh api -X PUT repos/abhi07mehta/Test-Arena/pulls/<n>/merge -f merge_method=squash`.
   Only add the `full-ci` label (or run the CI workflow by hand) when a change is OS-specific (paths, process spawning, packaging)
   so macOS and Windows run before merge. After merging, check the Linux CI run on `main`:
   `gh api 'repos/abhi07mehta/Test-Arena/actions/runs?branch=main' --jq '.workflow_runs[:3][] | [.name,.status,.conclusion]'`.
   (Deleting branches may be refused by the proxy; leaving merged `auto/*` branches is fine.)
6. Tick the item in `docs/PROGRESS.md`, add a one-line entry to its log (date, item, PR link), commit to `main`.
7. One item per session unless the item is tiny. Stop rather than leave `main` red.

## Engineering skills

Addy Osmani's agent-skills are vendored in `.claude/skills` (MIT, pinned; see `.claude/skills/VENDORED.md`; update with
`scripts/sync-agent-skills.sh <commit>`, never by hand). Use them as the default workflow:
`spec-driven-development` and `planning-and-task-breakdown` before larger items, `incremental-implementation` and
`test-driven-development` while building, `frontend-ui-engineering` + `accessibility-engineering` for any UI change
(follow `docs/DESIGN.md`), `security-and-hardening` for anything touching secrets, scope or the sidecar, and
`code-review-and-quality` (or `/quality-review`) on every diff before merging. `/ship` runs the release checklist.

## Rules

- Never commit secrets, API keys or `.env` files. Tests must not need network access or real API keys.
- Keep `cargo fmt`, `cargo clippy -D warnings` and `cargo test` green on Linux, macOS and Windows.
- Keep the driver protocol in `docs/ARCHITECTURE.md` in sync with `driver/src/index.ts` and `crates/testarena-driver`.
- Do not rewrite history on `main`, force-push `main`, delete the repository, change its visibility, or change repository settings.
- If an item needs a decision only the owner can make (paid services, licensing, scope changes), write it under "Questions for the owner" in `docs/PROGRESS.md` and move on to the next item.
- Licensing: MIT OR Apache-2.0. Only add dependencies with compatible licenses.
