import { ChevronRight, FolderOpen, Play, Settings2 } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { api, errorText } from "../lib/api";
import { ENGINE_LABEL, basename } from "../lib/format";
import { applyProgress, applyStarted, startLive, type LiveRun } from "../lib/live";
import type { Engine, Plan, RunOutcome, RunRequest, RunRow } from "../types";
import {
  Banner,
  Button,
  Kbd,
  Menu,
  MenuCheck,
  MenuContent,
  MenuLabel,
  MenuRadio,
  MenuRadioGroup,
  MenuSeparator,
  MenuTrigger,
  Skeleton,
  Spinner,
  Tab,
  TabList,
  TabPanel,
  Tabs,
  Tooltip,
} from "../ui";
import { History } from "./History";
import { LiveRunView } from "./LiveRun";
import { Overview } from "./Overview";
import { allFindings, Results } from "./Results";

export interface RunSettings {
  browsers: Engine[];
  viewport: "plan" | "desktop" | "tablet" | "phone";
  headed: boolean;
  video: boolean;
  trace: boolean;
}

export function toRequest(plan: Plan, s: RunSettings): RunRequest {
  const req: RunRequest = { headed: s.headed, video: s.video, trace: s.trace };
  const same = s.browsers.length === plan.browsers.length && s.browsers.every((b) => plan.browsers.includes(b));
  if (!same) req.browsers = plan.browsers.filter((b) => s.browsers.includes(b));
  if (s.viewport !== "plan") req.viewport = s.viewport;
  return req;
}

type TabId = "overview" | "results" | "history";

export function PlanScreen({
  path,
  onBusy,
  onResult,
  onLoaded,
}: {
  path: string;
  onBusy: (busy: boolean) => void;
  onResult: (passed: boolean, at: string) => void;
  onLoaded: (name: string) => void;
}) {
  const [plan, setPlan] = useState<Plan | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [tab, setTab] = useState<TabId>("overview");
  const [settings, setSettings] = useState<RunSettings | null>(null);
  const [live, setLive] = useState<LiveRun | null>(null);
  const [outcome, setOutcome] = useState<RunOutcome | null>(null);
  const [runError, setRunError] = useState<string | null>(null);
  const [runs, setRuns] = useState<RunRow[] | null>(null);
  const runRef = useRef<() => void>(() => {});

  const refreshRuns = useCallback(() => {
    api
      .listRuns(path)
      .then(setRuns)
      .catch(() => setRuns([]));
  }, [path]);

  const reload = useCallback(() => {
    setLoadError(null);
    api
      .loadPlan(path)
      .then((p) => {
        setPlan(p);
        onLoaded(p.name);
        setSettings((s) => s ?? { browsers: p.browsers, viewport: "plan", headed: false, video: false, trace: false });
      })
      .catch((e) => setLoadError(errorText(e)));
  }, [path, onLoaded]);

  useEffect(() => {
    reload();
    // Show the latest results straight away when there are any.
    api
      .listRuns(path)
      .then((rows) => {
        setRuns(rows);
        if (rows[0]) api.loadRun(rows[0].run_dir).then(setOutcome, () => {});
      })
      .catch(() => setRuns([]));
    // Only when the plan changes.
  }, [path]);

  const running = live !== null;

  // React state updates asynchronously, so a double click (or Ctrl+Enter and a click in the same
  // tick) could start two runs whose progress events would mix. A ref closes that window.
  const startingRef = useRef(false);

  async function run() {
    if (!plan || !settings || running || startingRef.current) return;
    startingRef.current = true;
    const req = toRequest(plan, settings);
    setRunError(null);
    setTab("results");
    setLive(startLive(req.browsers ?? plan.browsers, plan.goals));
    onBusy(true);
    const unlisten = await Promise.all([
      api.onRunStarted((s) => setLive((l) => (l ? applyStarted(l, s) : l))),
      api.onProgress((p) => setLive((l) => (l ? applyProgress(l, p) : l))),
    ]);
    try {
      const out = await api.runPlan(path, req);
      setOutcome(out);
      onResult(out.report.passed, out.report.started_at);
      refreshRuns();
    } catch (e) {
      setRunError(errorText(e));
    } finally {
      unlisten.forEach((u) => u());
      setLive(null);
      onBusy(false);
      startingRef.current = false;
    }
  }
  runRef.current = run;

  // Ctrl/Cmd+Enter runs the plan.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
        e.preventDefault();
        runRef.current();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  if (loadError) {
    return (
      <div className="p-8">
        <Banner
          tone="error"
          title="This plan could not be opened"
          actions={
            <Button size="sm" onClick={reload}>
              Try again
            </Button>
          }
        >
          {loadError}
        </Banner>
        <p className="mt-3 text-xs text-faint break-all">{path}</p>
      </div>
    );
  }

  if (!plan || !settings) {
    return (
      <div className="space-y-4 p-8" aria-busy="true" aria-label="Loading the plan">
        <Skeleton className="h-6 w-64" />
        <Skeleton className="h-4 w-96" />
        <Skeleton className="h-40 w-full" />
      </div>
    );
  }

  const findings = outcome ? allFindings(outcome.report).length : undefined;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <header className="flex h-12 shrink-0 items-center gap-3 border-b border-line px-6">
        <nav aria-label="Breadcrumb" className="flex min-w-0 flex-1 items-center gap-1.5 text-sm">
          <span className="text-faint">Plans</span>
          <ChevronRight size={14} className="text-faint" aria-hidden="true" />
          <h1 className="truncate font-semibold" title={path}>
            {plan.name}
          </h1>
          <span className="ml-2 truncate text-xs text-faint" title={path}>
            {basename(path)}
          </span>
        </nav>
        <RunOptions plan={plan} settings={settings} onChange={setSettings} disabled={running} />
        <Tooltip
          content={
            <span className="flex items-center gap-1.5">
              Run the plan <Kbd>Ctrl Enter</Kbd>
            </span>
          }
        >
          <Button
            variant="primary"
            onClick={run}
            disabled={running || settings.browsers.length === 0}
            icon={running ? <Spinner size={14} /> : <Play size={14} fill="currentColor" />}
          >
            {running ? "Running…" : outcome ? "Run again" : "Run"}
          </Button>
        </Tooltip>
      </header>

      <Tabs value={tab} onValueChange={(v) => setTab(v as TabId)} className="flex min-h-0 flex-1 flex-col">
        <TabList label="Plan sections">
          <Tab value="overview">Overview</Tab>
          <Tab value="results" count={running ? undefined : findings}>
            {running ? (
              <span className="flex items-center gap-1.5">
                <Spinner size={12} className="text-accent" /> Running
              </span>
            ) : (
              "Results"
            )}
          </Tab>
          <Tab value="history" count={runs?.length}>
            History
          </Tab>
        </TabList>
        <div className="min-h-0 flex-1 overflow-y-auto">
          {runError && (
            <div className="px-6 pt-5">
              <Banner tone="error" title="The run did not finish">
                {runError}
              </Banner>
            </div>
          )}
          <TabPanel value="overview" className="outline-none">
            <Overview plan={plan} path={path} settings={settings} />
          </TabPanel>
          <TabPanel value="results" className="outline-none">
            {live ? (
              <LiveRunView live={live} />
            ) : (
              <Results outcome={outcome} onRun={run} />
            )}
          </TabPanel>
          <TabPanel value="history" className="outline-none">
            <History
              runs={runs}
              current={outcome?.run_dir ?? null}
              onOpen={(dir) =>
                api.loadRun(dir).then(
                  (o) => {
                    setOutcome(o);
                    setTab("results");
                  },
                  (e) => setRunError(errorText(e)),
                )
              }
            />
          </TabPanel>
        </div>
      </Tabs>
    </div>
  );
}

function RunOptions({
  plan,
  settings,
  onChange,
  disabled,
}: {
  plan: Plan;
  settings: RunSettings;
  onChange: (s: RunSettings) => void;
  disabled: boolean;
}) {
  const set = (patch: Partial<RunSettings>) => onChange({ ...settings, ...patch });
  const toggle = (engine: Engine, on: boolean) =>
    set({ browsers: on ? [...settings.browsers, engine] : settings.browsers.filter((b) => b !== engine) });
  const changed =
    settings.browsers.length !== plan.browsers.length ||
    settings.viewport !== "plan" ||
    settings.headed ||
    settings.video ||
    settings.trace;
  return (
    <Menu>
      <MenuTrigger asChild>
        <Button disabled={disabled} icon={<Settings2 size={14} />} aria-label="Run options">
          Options
          {changed && <span className="size-1.5 rounded-full bg-accent" aria-label="changed" />}
        </Button>
      </MenuTrigger>
      <MenuContent>
        <MenuLabel>Browsers</MenuLabel>
        {plan.browsers.map((b) => (
          <MenuCheck
            key={b}
            checked={settings.browsers.includes(b)}
            onChange={(on) => toggle(b, on)}
            disabled={settings.browsers.length === 1 && settings.browsers.includes(b)}
          >
            {ENGINE_LABEL[b]}
          </MenuCheck>
        ))}
        <MenuSeparator />
        <MenuLabel>Viewport</MenuLabel>
        <MenuRadioGroup value={settings.viewport} onChange={(v) => set({ viewport: v as RunSettings["viewport"] })}>
          <MenuRadio value="plan">
            As in the plan{" "}
            <span className="text-faint">
              ({plan.viewport.width}×{plan.viewport.height})
            </span>
          </MenuRadio>
          <MenuRadio value="desktop">Desktop</MenuRadio>
          <MenuRadio value="tablet">Tablet</MenuRadio>
          <MenuRadio value="phone">Phone</MenuRadio>
        </MenuRadioGroup>
        <MenuSeparator />
        <MenuLabel>Evidence</MenuLabel>
        <MenuCheck checked={settings.headed} onChange={(headed) => set({ headed })}>
          Show browser windows
        </MenuCheck>
        <MenuCheck checked={settings.video} onChange={(video) => set({ video })}>
          Record video
        </MenuCheck>
        <MenuCheck checked={settings.trace} onChange={(trace) => set({ trace })}>
          Record Playwright trace
          {plan.secrets.length > 0 && <span className="ml-auto text-2xs text-warn">contains secrets</span>}
        </MenuCheck>
      </MenuContent>
    </Menu>
  );
}

export function OpenFolderButton({ dir }: { dir: string }) {
  return (
    <Button size="sm" variant="ghost" icon={<FolderOpen size={14} />} onClick={() => api.openReport(dir)}>
      Run folder
    </Button>
  );
}
