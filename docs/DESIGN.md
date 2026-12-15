# Test-Arena design

The design contract for the desktop app and the HTML report. UI changes follow this file; change the file first
when the design has to change. Implementation: `apps/desktop/src/styles/app.css` (tokens),
`apps/desktop/src/ui/` (components), `crates/testarena-core/src/report_html.rs` (report, same tokens).

## Who it is for and what the screens do

Test-Arena is a developer tool. People open it to answer three questions fast: *did it pass in every browser?*,
*what broke and where is the proof?*, and *what changed since last time?* Everything else is secondary.

| Screen | Job | Primary action |
| --- | --- | --- |
| Welcome | Get to a first run | Open a plan |
| Plan | Check what will run and what it may cost | Run |
| Run (live) | Show that work is happening, per browser | Wait / open the report when done |
| Results | Verdicts per goal × browser, findings with evidence | Open a failing cell |
| Goal detail | Step-by-step evidence for one goal in one browser | Read the timeline |
| History | Past runs of the open plans, what changed | Open a run |

## Principles

1. **Status first.** Pass, fail and blocked are visible within a second, by colour *and* icon *and* word.
2. **Evidence over adjectives.** Every finding links to the step and screenshot that proves it.
3. **Calm density.** A tool used daily: compact rows, small type, no hero sections, no decoration that is not information.
4. **Cost is never hidden.** Estimates before a run, spend after it.
5. **Local and private.** No web fonts, no CDNs, no telemetry. Everything ships in the bundle.
6. **Keyboard and screen reader are first-class.** WCAG 2.2 AA; every action reachable by keyboard; visible focus.

Patterns to reject: purple/indigo gradients, glassmorphism, oversized radii, card grids of equal weight, emoji as
icons, shadows for structure, centered marketing layouts, colour as the only signal.

## Tokens

Neutral zinc greys, one blue accent, semantic status colours. Light and dark follow the OS
(`prefers-color-scheme`); the app also offers a manual override.

| Token | Light | Dark | Use |
| --- | --- | --- | --- |
| `--bg` | `#ffffff` | `#0b0c0e` | Window background |
| `--bg-subtle` | `#f7f7f8` | `#111214` | Sidebar, table headers |
| `--surface` | `#ffffff` | `#16171a` | Panels |
| `--surface-hover` | `#f2f2f4` | `#1d1f23` | Row hover |
| `--border` | `#e4e4e7` | `#26282d` | Dividers, panel borders |
| `--border-strong` | `#d4d4d8` | `#34363c` | Inputs |
| `--fg` | `#18181b` | `#ededef` | Body text |
| `--fg-muted` | `#52525b` | `#b4b4bc` | Secondary text (≥ 4.5:1 on `--bg`) |
| `--fg-subtle` | `#6b6b74` | `#8f8f99` | Labels, meta (≥ 4.5:1 on `--bg`) |
| `--accent` | `#1d5fd6` | `#4c8dff` | Primary buttons, links, focus |
| `--accent-fg` | `#ffffff` | `#06122a` | Text on accent |
| `--pass` / `--pass-bg` | `#157046` / `#e8f5ee` | `#3fcf8e` / `#0f2a1d` | Pass |
| `--fail` / `--fail-bg` | `#c02626` / `#fdeceb` | `#ff6b6b` / `#331414` | Fail, high severity |
| `--warn` / `--warn-bg` | `#8f5400` / `#fdf3e1` | `#f5b544` / `#2e2210` | Blocked, medium severity |
| `--info` / `--info-bg` | `#1d5fd6` / `#e9f0fd` | `#7aa7ff` / `#132038` | Neutral findings |

- **Type:** system UI stack (`-apple-system, "Segoe UI", system-ui, sans-serif`), mono `ui-monospace, "SF Mono", "Cascadia Code", Menlo, monospace`.
  Scale (px): 11 label caps · 12 meta · 13 body (default) · 14 emphasis · 16 section · 20 page title. Line height 1.45; tabular numbers for figures.
- **Space:** 4 px grid: 2, 4, 6, 8, 12, 16, 20, 24, 32, 40. Nothing off-scale.
- **Radii:** 4 (badges, inputs), 6 (buttons), 8 (panels, dialogs). No pill shapes except status dots.
- **Elevation:** borders for structure. One shadow, for popovers and dialogs only.
- **Motion:** 120 ms ease-out for hover/press, 180 ms for panels; none when `prefers-reduced-motion`.
- **Icons:** Lucide (ISC), 16 px in UI, 14 px inline, stroke 1.75.

Status mapping (always icon + word + colour):

| Verdict | Icon | Colour |
| --- | --- | --- |
| Pass | `CircleCheck` | `--pass` |
| Fail | `CircleX` | `--fail` |
| Blocked | `CircleSlash` | `--warn` |
| Running | spinner | `--accent` |
| Not run / error | `CircleAlert` | `--fail` |

## Layout

```
┌────────────┬──────────────────────────────────────────────────────────┐
│ ◆ Test-Arena│  Plans / Demo shop e2e                  [Options ▾] [▶ Run] │
│            ├──────────────────────────────────────────────────────────┤
│ PLANS      │  Overview · Results · History                             │
│ ● Demo shop│                                                          │
│ ○ Checkout │   (tab content)                                          │
│            │                                                          │
│ + Open plan│                                                          │
│            │                                                          │
│ ⚙ Settings │                                                          │
└────────────┴──────────────────────────────────────────────────────────┘
```

- Sidebar 240 px, collapsible below 900 px wide. Lists recently opened plans with the last run's status dot.
- Header: breadcrumb left, actions right. The Run button is the only primary button on a screen.
- Content max width 1200 px, left-aligned, 24 px gutters.
- Minimum window 960 × 640.

## Components

`Button` (primary, secondary, ghost, danger; sm/md; loading), `IconButton`, `Badge`/`StatusPill`, `Tabs`, `Menu`,
`Dialog`, `Tooltip`, `Switch`, `Select`, `Panel` (header, body), `Stat`, `DataTable`, `EmptyState`, `ErrorBanner`,
`Kbd`, `Spinner`, `Skeleton`. Built on Radix primitives (MIT) for focus management and ARIA, styled with Tailwind
utilities over the tokens above.

## States every screen handles

Empty, loading (skeletons, not spinners, for content), running (live), success, partial failure, error (banner with
the error text and a next step), and "outside the app" (browser preview without Tauri: a notice, controls disabled).

## The HTML report

Same tokens and status mapping, one self-contained file, printable. Its Content-Security-Policy is
`default-src 'none'; img-src data:; style-src 'unsafe-inline'`: no scripts, nothing remote; screenshots are embedded
as data URIs and all page and model text is escaped. Light and dark follow `prefers-color-scheme`.

- Header: plan, site, overall verdict pill ("N of M goal results did not pass", where a goal a browser never ran
  counts as not passed), stats (started, duration, browsers, viewport, model, model use).
- A banner per browser that could not finish; changes since the last run.
- Goal × browser matrix: verdict pills with step counts, each a link to its goal card; failure reasons under the goal.
- Findings and accessibility problems, the same one in several browsers listed once with where it was seen.
- Per browser, a card per goal with a step timeline (failed steps red, reported bugs amber) and screenshots in
  disclosures; cards of goals that did not pass start open.

![HTML report](images/report.png)

## Screens

| | |
| --- | --- |
| ![Results](images/app-results.png) | ![Live run](images/app-live-run.png) |

## Checking the design

- `cd apps/desktop && npm test` covers formatting, live-run state and the results view (Vitest + Testing Library).
- The HTML report is checked with axe-core in both themes too: no violations.
- Every screen is checked with axe-core (WCAG 2.2 AA + best practices) in light and dark: no violations. The only
  notice is the `region` best practice for the portalled options menu, which is expected for popups.

## Accessibility checklist

- Contrast ≥ 4.5:1 for text, ≥ 3:1 for UI boundaries and focus rings (checked for both themes).
- Focus ring: 2 px `--accent` outline, 2 px offset, never removed.
- Landmarks: `nav` (sidebar), `main`, one `h1` per screen, no skipped heading levels.
- Live run progress in a polite live region; verdict changes announced once.
- Tables have header cells with scope; icon-only buttons have labels; motion respects reduced-motion.
