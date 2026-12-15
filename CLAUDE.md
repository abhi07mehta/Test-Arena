# Working on Test-Arena (instructions for Claude sessions)

Test-Arena is an open-source, local-first, AI-driven cross-browser testing tool. Read `docs/PRD.md` and `docs/ARCHITECTURE.md` before larger changes, and `docs/PROGRESS.md` for what's done and what's next.

## How autonomous sessions work

1. Read `docs/PROGRESS.md`. Take the **first unchecked item** in the current phase (or finish an item marked in progress).
2. Create a branch `auto/<short-slug>` from `main`.
3. Implement the item in small, reviewable commits. Add tests for every behaviour change.
4. Push the branch and wait for CI: `gh run list -R abhi07mehta/Test-Arena --branch <branch>` / `gh run watch <id>`.
   CI is the compiler: the cloud workspace usually cannot download crates, so never claim code compiles until CI is green.
5. Fix until CI is green, then merge into `main` with a fast-forward or squash (`gh pr create` + `gh pr merge --squash --delete-branch`).
6. Tick the item in `docs/PROGRESS.md`, add a one-line entry to its log (date, item, PR link), commit to `main`.
7. One item per session unless the item is tiny. Stop rather than leave `main` red.

## Rules

- Never commit secrets, API keys or `.env` files. Tests must not need network access or real API keys.
- Keep `cargo fmt`, `cargo clippy -D warnings` and `cargo test` green on Linux, macOS and Windows.
- Keep the driver protocol in `docs/ARCHITECTURE.md` in sync with `driver/src/index.ts` and `crates/testarena-driver`.
- Do not rewrite history on `main`, force-push `main`, delete the repository, change its visibility, or change repository settings.
- If an item needs a decision only the owner can make (paid services, licensing, scope changes), write it under "Questions for the owner" in `docs/PROGRESS.md` and move on to the next item.
- Licensing: MIT OR Apache-2.0. Only add dependencies with compatible licenses.
