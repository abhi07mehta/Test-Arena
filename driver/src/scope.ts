// Origin allow-list ("scope guard"). Kept free of Playwright imports so it can
// be unit-tested without a browser.

/**
 * Whether a main-frame navigation to `url` may proceed. An empty allow-list
 * means no restriction. `about:blank` is always allowed; other non-HTTP(S)
 * URLs (file:, data:, javascript:) are not.
 */
export function isAllowedNavigation(url: string, allowedOrigins: readonly string[]): boolean {
  if (allowedOrigins.length === 0) return true;
  if (url === "about:blank") return true;
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    return false;
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return false;
  return allowedOrigins.some((o) => sameOrigin(o, parsed.origin));
}

function sameOrigin(allowed: string, origin: string): boolean {
  try {
    return new URL(allowed).origin === origin;
  } catch {
    return false;
  }
}
