"""Check the report of a scripted e2e run against what the demo shop must produce.

usage: python3 demo-app/plans/e2e_check.py <run folder>
"""
import os
import json
import pathlib
import sys

run = pathlib.Path(sys.argv[1])
report = json.loads((run / "report.json").read_text())
html = (run / "report.html").read_text()
raw = (run / "report.json").read_text()
problems = []


def expect(ok, message):
    if not ok:
        problems.append(message)


expected_verdicts = ["pass", "fail", "fail", "fail", "fail", "pass"]
plan = (pathlib.Path(__file__).parent / "e2e.yaml").read_text()
planned = next(l for l in plan.splitlines() if l.startswith("browsers:"))
planned = [e.strip() for e in planned.split("[", 1)[1].split("]", 1)[0].split(",")]
# Set when the run was narrowed with `--browsers` (e.g. by scripts/ci-local.sh).
if os.environ.get("E2E_BROWSERS"):
    planned = [e.strip() for e in os.environ["E2E_BROWSERS"].split(",")]
secret = sys.argv[2] if len(sys.argv) > 2 else None

for browser in report["browsers"]:
    engine = browser["engine"]
    goals = browser["goals"]
    expect(browser["error"] is None, f"{engine}: run error {browser['error']}")
    expect([g["verdict"] for g in goals] == expected_verdicts,
           f"{engine}: verdicts {[g['verdict'] for g in goals]}")
    kinds = {f["kind"] for g in goals for f in g["findings"]}
    expect("bug" in kinds, f"{engine}: reported bug missing")
    expect("page_error" in kinds, f"{engine}: water bottle page error not detected")
    expect("blocked_navigation" in kinds, f"{engine}: blog link not blocked")
    order_steps = goals[4]["steps"]
    order_click = next(s for s in order_steps if s["decision"].get("action", {}).get("element") == "#place-order")
    if engine == "firefox":
        # Planted bug 6: the order button is disabled in Firefox.
        expect(not order_click["ok"], "firefox: place order should fail (button disabled)")
        expect("http_error" not in kinds, "firefox: no checkout request expected")
    else:
        expect(order_click["ok"], f"{engine}: place order click failed: {order_click['error']}")
        expect("http_error" in kinds, f"{engine}: checkout 500 not detected")
    signed_in = goals[0]["steps"][-1]["url"]
    expect(signed_in.endswith("/account"), f"{engine}: sign-in ended on {signed_in}")
    # Screenshots are best effort (a busy runner can time one out), but nearly
    # every step must have one, and every recorded path must exist.
    steps = [s for g in goals for s in g["steps"]]
    shots = [s["screenshot"] for s in steps if s.get("screenshot")]
    expect(len(shots) >= 0.9 * len(steps), f"{engine}: only {len(shots)} screenshots for {len(steps)} steps")
    for shot in shots:
        expect((run / shot).is_file(), f"{engine}: screenshot {shot} listed but missing")

engines = [b["engine"] for b in report["browsers"]]
expect(engines == planned, f"browsers {engines}, plan has {planned}")
expect((run.parent / "history.db").is_file(), "run history database missing next to the run folders")
expect(not report["passed"], "run should not pass")
expect("<script" not in html, "report.html contains a script")
if secret:
    expect(secret not in raw and secret not in html, "secret value leaked into the report")
    expect("{{DEMO_PASSWORD}}" in raw, "secret placeholder missing from the report")

if problems:
    print("e2e check FAILED:")
    for p in problems:
        print(" -", p)
    sys.exit(1)
print(f"e2e check passed: {len(report['browsers'])} browser(s), {sum(len(g['steps']) for b in report['browsers'] for g in b['goals'])} steps")
