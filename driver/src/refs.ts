// Element refs and snapshot helpers. Kept free of Playwright imports so they
// can be unit-tested without a browser.

/** Upper bound on snapshot size, to keep prompts (and model cost) bounded. */
export const MAX_SNAPSHOT_CHARS = 30_000;

const REF = /^\[?(?:ref=)?((?:f\d+)?e\d+)\]?$/;

/** Parse an element ref as the model may write it: `e5`, `ref=e5` or `[ref=e5]`. */
export function parseRef(element: string): string | null {
  return REF.exec(element.trim())?.[1] ?? null;
}

/** Cut a snapshot at a line boundary, saying how much was left out. */
export function truncateSnapshot(snapshot: string, maxChars: number): string {
  if (snapshot.length <= maxChars) return snapshot;
  const cut = snapshot.lastIndexOf("\n", maxChars);
  const kept = snapshot.slice(0, cut > 0 ? cut : maxChars);
  const omitted = snapshot.slice(kept.length).split("\n").filter((l) => l.trim()).length;
  return `${kept}\n- note: snapshot truncated, ${omitted} more line(s) not shown; scroll to see more`;
}
