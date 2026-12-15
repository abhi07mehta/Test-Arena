# Production-readiness audit (2026-12-15)

A pass over the codebase with the vendored agent-skills (`security-and-hardening`, `accessibility-engineering`,
`performance-optimization`, `code-review-and-quality`, `ci-cd-and-automation`). Each row says what was checked, what
was found and what happened. Re-run the checks below before a release; `scripts/ci-local.sh` covers most of them.

## Security

| Area | Check | Result |
| --- | --- | --- |
| Dependencies (Rust) | `cargo deny check` on both workspaces: RustSec advisories, licences, sources | Clean. rusqlite 0.44 taken from Dependabot. |
| Dependencies (npm) | `npm audit --omit=dev` in `driver/`, `apps/desktop/`; `packaging/npm` has no dependencies | 0 vulnerabilities. |
| Secrets | Secret values masked in observations, page events, step errors and bug text before the model, logs or reports see them; the model only ever sees `{{NAME}}` | OK, covered by `secrets_reach_the_page_but_never_the_model`. Screenshots can still show a secret typed into a non-password field; documented below. |
| HTML report | CSP `default-src 'none'`, no scripts, all page/model text escaped, screenshots as data URIs | OK, covered by `html_report_is_self_contained_and_escaped`. |
| Report screenshots | Screenshot paths come from `report.json`; a tampered file could point elsewhere | Fixed: only plain relative paths inside the run folder are read. |
| Desktop webview | CSP `default-src 'self'`, capabilities `core:default` + `dialog:allow-open`; no `innerHTML`/`eval` in the frontend | OK. |
| Desktop commands | Paths the UI passes back (from disk, e.g. `history.db`) | Fixed: see Code review. |
| Scope | Navigation outside `scope.allow` is blocked and reported | OK, covered by tests and the E2E (`blocked navigation`). |
| CI / release | Pinned major action versions, least-privilege `permissions` (CI and E2E workflows were missing a block: now `contents: read`), signing and publishing skip without secrets, SBOM, provenance | OK. Actions moved to checkout v7, setup-node v7, upload-artifact v7, download-artifact v8, attest-build-provenance v4 (inputs checked). |

## Accessibility

| Area | Check | Result |
| --- | --- | --- |
| Desktop app | axe-core, WCAG 2.2 AA + best practices, every screen, light and dark | Clean, except the expected `region` notice for the portalled menu. |
| HTML report | axe-core on a three-browser report, light and dark | 0 violations. |
| Keyboard | Focus rings on every control, Ctrl/Cmd+O and Ctrl/Cmd+Enter shortcuts, menus and sheets via Radix | OK. |

## Performance

| Area | Check | Result |
| --- | --- | --- |
| Desktop bundle | `vite build` | 384 kB JS (120 kB gzip), 27 kB CSS. Fine for a local app. |
| HTML report size | Every screenshot was embedded; a long run (hundreds of steps on a real site) would reach tens of MB | Fixed: screenshots are embedded up to 20 MiB, later ones become links to the files next to the report. |
| Live progress | One event per step over Tauri IPC; the reducer keeps only the latest step per goal | OK. |

## Code review

An independent review (a fresh agent given only the files) of the report renderer, the desktop commands and the
live-run state. Every finding was fixed with a test:

| Severity | Finding | Fix |
| --- | --- | --- |
| Medium | Desktop commands trusted run folders from `history.db`, which a cloned plan repository could ship: `open_report` would open any folder holding a `report.json` (an `.app` bundle on macOS launches), `read_screenshot` read any PNG | `run_folder()` accepts only a timestamp-named folder directly inside `test-arena-runs`, symlinks resolved; screenshots must resolve inside it; only that folder or its `report.html` is opened |
| Medium | Sync commands (screenshots, history, `node --version`) ran on the main thread; report writing blocked an async worker | Commands run off the main thread (`#[tauri::command(async)]`); history and `report.html` are written on a blocking thread |
| Low | "All browsers" counted occurrences, not browsers | Counts distinct browsers |
| Low | An unreadable screenshot used up the embed budget | Skipped instead |
| Low | Live view kept a finished goal highlighted; an unknown goal index could push progress over 100 %; a double click could start two runs | Current goal cleared on finish, unknown goals ignored, a ref guards the run button |

The review found no problems with escaping or HTML structure, the screenshot path guard, or the pass counts.

## Dependency updates (Dependabot)

| PR | Decision |
| --- | --- |
| #20, #22 rusqlite 0.44 | Taken in the audit PR (both workspaces). MSRV 1.89 still holds. |
| #23 GitHub Actions | Taken in the audit PR. |
| #21 Playwright 1.66 | Not taken yet: it needs Chromium build 1259 and the local gate's container only has 1243 (the Playwright CDN is not reachable). Gate it with the `full-ci` label, or locally after `npx playwright install`. |
| #24, #25 TypeScript 7 | Closed. A compiler major; upgrade by hand with a full gate run. Majors are now ignored in `dependabot.yml`. |
| #26 @types/node 26 | Closed. It must follow the supported Node version (`engines: >=20`). Majors are now ignored. |

## Known limits

- Screenshots are evidence of what the page showed. A secret typed into a field that is not `type=password` can
  appear in a screenshot. Use password fields for passwords. (A switch to turn screenshots off is a possible follow-up.)
- The local gate runs Chromium only. Firefox and WebKit run on GitHub CI (nightly, and PRs with `full-ci`).
