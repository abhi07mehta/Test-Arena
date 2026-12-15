# Contributing to Test-Arena

Thanks for helping! Test-Arena is an open-source, local-first AI testing tool, and every kind of contribution helps: code, docs, bug reports, test plans and ideas.

## Ground rules

- Be kind and constructive. We follow the [Contributor Covenant](https://www.contributor-covenant.org/version/2/1/code_of_conduct/).
- Keep the privacy promise: no telemetry, no data leaving the user's machine except to the model provider they configured.
- Discuss large changes in an issue first so effort isn't wasted.

## Getting set up

```bash
git clone https://github.com/abhi07mehta/Test-Arena.git
cd Test-Arena
cargo test --workspace
cd driver && npm install && npm run build
```

## Before you open a pull request

```bash
cargo fmt --all
scripts/ci-local.sh            # everything CI runs on Linux; logs in target/ci-local/
scripts/ci-local.sh rust       # or just some stages: rust desktop driver e2e deny
```

`ci-local.sh` needs Rust, Node 22, Playwright's Chromium (`cd driver && npx playwright install chromium`),
`cargo install --locked cargo-deny`, and on Linux the Tauri system libraries (see `.github/workflows/ci.yml`).
Maintainers gate pull requests with `scripts/ci-local.sh --report`, which posts a `local-ci` status on the PR's
head commit. GitHub Actions runs Linux after merges to `main` and the full Linux/macOS/Windows matrix nightly;
add the `full-ci` label to a PR to run that matrix before merging.

- One focused change per PR, with a clear description of what and why.
- Add or update tests for behaviour changes.
- Update `docs/` when you change architecture, the plan format or the driver protocol.
- Write commit messages in the imperative mood: "Add WebKit launch option".

## Where things live

| Area | Path |
| --- | --- |
| Plan format, agent loop | `crates/testarena-core` |
| Model providers | `crates/testarena-ai` |
| Browser driver, JSON-RPC client | `crates/testarena-driver` |
| CLI | `crates/testarena-cli` |
| Playwright sidecar | `driver/` |

## Releasing

Maintainers only.

1. Bump `version` in `[workspace.package]` of `Cargo.toml` (and in `apps/desktop`), update `Cargo.lock` with `cargo check`, and merge that to `main`.
2. Tag the merge commit and push the tag: `git tag v0.1.0 && git push origin v0.1.0`. Tags with a hyphen (`v0.1.0-rc.1`) become pre-releases.
3. `.github/workflows/release.yml` builds the CLI for Linux (x64, arm64), macOS (Apple silicon, Intel) and Windows (x64), packs each with the built sidecar and a checksum, smoke-tests it, and publishes a GitHub release with generated notes.

Pull requests that change `release.yml` run the build and smoke test without publishing.

## Reporting bugs and security issues

- Bugs: open a GitHub issue with steps to reproduce, your OS, and the plan file if possible (remove any secrets).
- Security issues: please do **not** open a public issue — see [SECURITY.md](SECURITY.md).

## License

By contributing, you agree that your contributions are dual licensed under MIT OR Apache-2.0, as described in the [README](README.md#license).
