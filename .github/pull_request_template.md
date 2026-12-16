## What and why

<!-- One paragraph. Link the PROGRESS.md item or issue. -->

## How it was checked

- [ ] `scripts/ci-local.sh --report` passed on the head commit (fmt, clippy, tests, builds, E2E, cargo deny)
- [ ] Tests added or updated for every behaviour change
- [ ] UI changes follow docs/DESIGN.md (light and dark, keyboard, axe clean)
- [ ] Driver protocol changes are mirrored in docs/ARCHITECTURE.md
- [ ] No secrets, keys or `.env` files; new dependencies are MIT/Apache-compatible (`cargo deny` passes)
- [ ] `full-ci` label added if the change is OS-specific (paths, processes, packaging)
