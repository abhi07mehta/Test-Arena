import { useEffect, useState } from "react";
import { api } from "./api";

const cache = new Map<string, string>();

/** A run screenshot as a data URL (cached), or null while loading or on error. */
export function useScreenshot(runDir: string | null, file: string | null | undefined, enabled = true): string | null {
  const key = runDir && file ? `${runDir}\n${file}` : null;
  const [url, setUrl] = useState<string | null>(key ? (cache.get(key) ?? null) : null);
  useEffect(() => {
    if (!key || !enabled || !runDir || !file) {
      setUrl(null);
      return;
    }
    const hit = cache.get(key);
    if (hit) {
      setUrl(hit);
      return;
    }
    let live = true;
    api
      .readScreenshot(runDir, file)
      .then((u) => {
        if (cache.size > 200) cache.clear();
        cache.set(key, u);
        if (live) setUrl(u);
      })
      .catch(() => live && setUrl(null));
    return () => {
      live = false;
    };
  }, [key, enabled, runDir, file]);
  return url;
}
