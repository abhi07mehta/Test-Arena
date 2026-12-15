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
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
(cd driver && npm run build)
```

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

## Reporting bugs and security issues

- Bugs: open a GitHub issue with steps to reproduce, your OS, and the plan file if possible (remove any secrets).
- Security issues: please do **not** open a public issue — see [SECURITY.md](SECURITY.md).

## License

By contributing, you agree that your contributions are dual licensed under MIT OR Apache-2.0, as described in the [README](README.md#license).
