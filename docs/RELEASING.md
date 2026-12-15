# Releasing Test-Arena

Maintainers only. The `/ship` skill command walks through the same checklist.

## Checklist

1. **Main is green.** The last CI and E2E runs on `main` passed (`gh api 'repos/abhi07mehta/Test-Arena/actions/runs?branch=main&per_page=4'`),
   and the nightly macOS/Windows run passed.
2. **Changelog.** `CHANGELOG.md`'s `[Unreleased]` section describes every user-visible change.
3. **Prepare.** On a branch: `scripts/release.sh 0.1.0` (or `0.1.0-rc.1` for a pre-release). It bumps every
   package version, dates the changelog section, refreshes lockfiles and commits. Open a PR, gate it with
   `scripts/ci-local.sh --report`, and merge.
4. **Dry run (optional).** Actions → Release → Run workflow on `main`. It builds everything and uploads a
   `release-dry-run` artifact (archives, installers, SBOM, `SHA256SUMS`, formula, notes) without publishing.
5. **Tag.** `git tag -a v0.1.0 -m "Test-Arena v0.1.0" <merge-sha> && git push origin v0.1.0`.
   The workflow checks that the tag matches every package version before building.
6. **Verify.** On the release page: archives for 5 CLI targets, installers (`.dmg`, `.msi`/`-setup.exe`,
   `.AppImage`/`.deb`), `SHA256SUMS`, `test-arena.rb`, the SPDX SBOM. Check provenance with
   `gh attestation verify <file> --repo abhi07mehta/Test-Arena`, and run the installer on a clean machine:
   `curl -fsSL https://raw.githubusercontent.com/abhi07mehta/Test-Arena/main/scripts/install.sh | sh`.

## What the release workflow does

| Job | Output |
| --- | --- |
| Check version | Fails unless the tag and all package versions agree (`scripts/check-versions.sh`) |
| CLI | `test-arena-<v>-<target>.tar.gz`/`.zip` for Linux x64/arm64, macOS x64/arm64, Windows x64, smoke-tested; signed when secrets exist |
| Desktop | Tauri installers with the sidecar bundled; signed and notarized on macOS when secrets exist |
| Publish | SPDX SBOM, `SHA256SUMS`, Homebrew formula, build-provenance attestation, GitHub release with notes from the changelog |
| npm | Publishes `packaging/npm` as `test-arena` (with npm provenance) when `NPM_TOKEN` exists |
| Homebrew tap | Pushes `Formula/test-arena.rb` to the tap repo when `HOMEBREW_TAP_TOKEN` exists |

## Secrets and settings

All optional: the jobs that need them skip themselves when they are missing.

| Secret | For |
| --- | --- |
| `APPLE_CERTIFICATE` (base64 .p12), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY` | Signing macOS binaries and the app ("Developer ID Application: …") |
| `APPLE_ID`, `APPLE_PASSWORD` (app-specific password), `APPLE_TEAM_ID` | Notarization |
| `WINDOWS_CERTIFICATE` (base64 .pfx), `WINDOWS_CERTIFICATE_PASSWORD` | Authenticode signing of `test-arena.exe` |
| `NPM_TOKEN` | Publishing the npm wrapper (automation token for the `test-arena` package) |
| `HOMEBREW_TAP_TOKEN` | A fine-grained token with contents write on the tap repo |

The tap repo defaults to `abhi07mehta/homebrew-test-arena` (users run `brew install abhi07mehta/test-arena/test-arena`);
set the repository variable `HOMEBREW_TAP` to use another.

## Versioning

Semantic Versioning. Before 1.0, minor versions may change the plan format or the report schema; the changelog
says how to migrate. The report has its own `version` field, and the driver protocol is versioned in
`docs/ARCHITECTURE.md`.
