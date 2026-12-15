// Accessibility audit with axe-core. Only this bundled script runs in pages;
// the model can never send JavaScript.
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import type { Page } from "playwright";

/** WCAG 2.0/2.1 A and AA rules. */
export const AXE_TAGS = ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"];
/** Elements listed per rule; the count covers all of them. */
export const MAX_TARGETS = 3;

export interface Violation {
  id: string;
  impact: string | null;
  help: string;
  helpUrl: string;
  nodes: number;
  targets: string[];
}

let axeSource: string | undefined;
function axe(): string {
  axeSource ??= readFileSync(createRequire(import.meta.url).resolve("axe-core/axe.min.js"), "utf8");
  return axeSource;
}

/** Shrink axe results to what a report needs. */
export function summarize(violations: any[]): Violation[] {
  return violations.map((v) => ({
    id: String(v.id),
    impact: v.impact ?? null,
    help: String(v.help ?? v.id),
    helpUrl: String(v.helpUrl ?? ""),
    nodes: Array.isArray(v.nodes) ? v.nodes.length : 0,
    targets: (Array.isArray(v.nodes) ? v.nodes : [])
      .slice(0, MAX_TARGETS)
      .map((n: any) => (Array.isArray(n.target) ? n.target.flat().join(" ") : String(n.target))),
  }));
}

export async function audit(page: Page): Promise<Violation[]> {
  const loaded = await page.evaluate(() => typeof (window as any).axe?.run === "function");
  if (!loaded) await page.evaluate(axe());
  const result = await page.evaluate(
    (tags) =>
      (window as any).axe.run(document, {
        runOnly: { type: "tag", values: tags },
        resultTypes: ["violations"],
        iframes: false,
      }),
    AXE_TAGS,
  );
  return summarize(result.violations ?? []);
}
