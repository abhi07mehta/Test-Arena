// Typed wrappers around the Tauri commands and events (src-tauri/src/commands.rs).
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type { AppInfo, Plan, Progress, RunOutcome, RunRequest, RunRow, RunStarted } from "../types";

export const inApp = (): boolean => isTauri();

export const api = {
  loadPlan: (path: string) => invoke<Plan>("load_plan", { path }),
  runPlan: (path: string, options: RunRequest) => invoke<RunOutcome>("run_plan", { path, options }),
  listRuns: (path: string, limit = 50) => invoke<RunRow[]>("list_runs", { path, limit }),
  loadRun: (runDir: string) => invoke<RunOutcome>("load_run", { runDir }),
  readScreenshot: (runDir: string, file: string) => invoke<string>("read_screenshot", { runDir, file }),
  openReport: (path: string) => invoke<void>("open_report", { path }),
  appInfo: () => invoke<AppInfo>("app_info"),
  onRunStarted: (f: (s: RunStarted) => void): Promise<UnlistenFn> =>
    listen<RunStarted>("run-started", (e) => f(e.payload)),
  onProgress: (f: (p: Progress) => void): Promise<UnlistenFn> =>
    listen<Progress>("run-progress", (e) => f(e.payload)),
};

/** Asks for a plan file; null when the dialog is cancelled. */
export async function pickPlan(): Promise<string | null> {
  const picked = await open({
    title: "Open a test plan",
    multiple: false,
    directory: false,
    filters: [{ name: "Test-Arena plan", extensions: ["yaml", "yml"] }],
  });
  return typeof picked === "string" ? picked : null;
}

/** Error text from a rejected command (Tauri rejects with a string). */
export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}
