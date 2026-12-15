import { useCallback, useEffect, useState } from "react";
import { api, errorText, inApp, pickPlan } from "./lib/api";
import { loadRecent, recordResult, removeRecent, saveRecent, touchRecent, type RecentPlan } from "./lib/recent";
import { useTheme } from "./lib/theme";
import type { AppInfo } from "./types";
import { Banner, TooltipProvider } from "./ui";
import { PlanScreen } from "./screens/PlanScreen";
import { Sidebar } from "./screens/Sidebar";
import { Welcome } from "./screens/Welcome";

export function App() {
  const [theme, setTheme] = useTheme();
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [recent, setRecentState] = useState<RecentPlan[]>(() => loadRecent());
  const [current, setCurrent] = useState<string | null>(() => loadRecent()[0]?.path ?? null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const tauri = inApp();

  const setRecent = useCallback((f: (r: RecentPlan[]) => RecentPlan[]) => {
    setRecentState((r) => {
      const next = f(r);
      saveRecent(next);
      return next;
    });
  }, []);

  useEffect(() => {
    if (tauri) api.appInfo().then(setInfo, () => setInfo(null));
  }, [tauri]);

  const openPlan = useCallback(async () => {
    if (busy || !tauri) return;
    setError(null);
    try {
      const path = await pickPlan();
      if (path) setCurrent(path);
    } catch (e) {
      setError(errorText(e));
    }
  }, [busy, tauri]);

  // Ctrl/Cmd+O opens a plan.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key.toLowerCase() === "o" && (e.metaKey || e.ctrlKey)) {
        e.preventDefault();
        void openPlan();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [openPlan]);

  const onLoaded = useCallback(
    (name: string) => {
      if (current) setRecent((r) => touchRecent(r, current, name));
    },
    [current, setRecent],
  );

  return (
    <TooltipProvider>
      <div className="flex h-full min-h-0">
        <Sidebar
          recent={recent}
          current={current}
          busy={busy}
          info={info}
          theme={theme}
          onTheme={setTheme}
          onOpen={openPlan}
          onPick={(p) => !busy && setCurrent(p)}
          onForget={(p) => setRecent((r) => removeRecent(r, p))}
        />
        <main className="flex min-w-0 flex-1 flex-col">
          {!tauri && (
            <div className="px-6 pt-4">
              <Banner tone="warn" title="Preview outside the Test-Arena app">
                The interface is running in a plain browser, so plans cannot be opened or run.
              </Banner>
            </div>
          )}
          {error && (
            <div className="px-6 pt-4">
              <Banner tone="error" title="Something went wrong">
                {error}
              </Banner>
            </div>
          )}
          {current ? (
            <PlanScreen
              key={current}
              path={current}
              onBusy={setBusy}
              onLoaded={onLoaded}
              onResult={(passed, at) => setRecent((r) => recordResult(r, current, passed, at))}
            />
          ) : (
            <div className="min-h-0 flex-1 overflow-y-auto">
              <Welcome info={info} inApp={tauri} onOpen={openPlan} />
            </div>
          )}
        </main>
      </div>
    </TooltipProvider>
  );
}
