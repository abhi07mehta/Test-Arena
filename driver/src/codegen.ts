// Stable Playwright locators for the elements the agent acts on, so a run
// can be exported as a test. Pure helpers; no Playwright imports.

export interface RoleName {
  role: string;
  /** Accessible name, or null when the snapshot shows none. */
  name: string | null;
}

/** Role and accessible name of the element with `ref` in an `ai` aria snapshot. */
export function roleOf(snapshot: string, ref: string): RoleName | null {
  const tag = `[ref=${ref}]`;
  const line = snapshot.split("\n").find((l) => l.includes(tag));
  if (!line) return null;
  const m = /^\s*- ([a-z]+)(?: ("(?:[^"\\]|\\.)*"))?/.exec(line);
  if (!m) return null;
  let name: string | null = null;
  if (m[2]) {
    try {
      name = JSON.parse(m[2]);
    } catch {
      return null;
    }
  }
  return { role: m[1], name };
}

/** A single-quoted TypeScript string literal. */
export function tsString(s: string): string {
  return `'${s.replace(/\\/g, "\\\\").replace(/'/g, "\\'").replace(/\n/g, "\\n").replace(/\r/g, "\\r")}'`;
}

/** Code for a role locator, e.g. `page.getByRole('button', { name: 'Go', exact: true }).nth(1)`. */
export function roleLocatorCode(r: RoleName, nth: number, count: number): string {
  const opts = r.name !== null ? `, { name: ${tsString(r.name)}, exact: true }` : "";
  const base = `page.getByRole(${tsString(r.role)}${opts})`;
  return count > 1 ? `${base}.nth(${nth})` : base;
}

/** Code for a plain selector (used by scripted plans). */
export function selectorLocatorCode(selector: string): string {
  return `page.locator(${tsString(selector)}).first()`;
}
