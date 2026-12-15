// Browser page options for a viewport sent by the core.

export interface ViewportParam {
  width: number;
  height: number;
  /** Touch events and mobile meta-viewport handling. */
  mobile?: boolean;
}

export interface PageOptions {
  viewport: { width: number; height: number };
  hasTouch?: boolean;
  isMobile?: boolean;
}

export const DEFAULT_VIEWPORT = { width: 1280, height: 800 };

export function pageOptions(engine: string, v: ViewportParam | undefined): PageOptions {
  if (!v) return { viewport: DEFAULT_VIEWPORT };
  const opts: PageOptions = { viewport: { width: v.width, height: v.height } };
  if (v.mobile) {
    opts.hasTouch = true;
    // Firefox throws on isMobile; it still gets the small window and touch.
    if (engine !== "firefox") opts.isMobile = true;
  }
  return opts;
}
