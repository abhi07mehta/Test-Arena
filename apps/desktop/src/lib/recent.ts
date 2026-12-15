// Recently opened plans, kept in localStorage.


export interface RecentPlan {
  path: string;
  name: string;
  /** Overall result of the last run from this app, if any. */
  last?: { passed: boolean; at: string };
}

const KEY = "test-arena.recent-plans";
export const MAX_RECENT = 12;

export function loadRecent(storage: Storage = localStorage): RecentPlan[] {
  try {
    const v = JSON.parse(storage.getItem(KEY) ?? "[]");
    return Array.isArray(v) ? v.filter((p) => typeof p?.path === "string" && typeof p?.name === "string") : [];
  } catch {
    return [];
  }
}

export function saveRecent(list: RecentPlan[], storage: Storage = localStorage): void {
  storage.setItem(KEY, JSON.stringify(list.slice(0, MAX_RECENT)));
}

/** Moves (or adds) a plan to the top, keeping what is known about its last run. */
export function touchRecent(list: RecentPlan[], path: string, name: string): RecentPlan[] {
  const old = list.find((p) => p.path === path);
  return [{ ...old, path, name }, ...list.filter((p) => p.path !== path)].slice(0, MAX_RECENT);
}

export function recordResult(list: RecentPlan[], path: string, passed: boolean, at: string): RecentPlan[] {
  return list.map((p) => (p.path === path ? { ...p, last: { passed, at } } : p));
}

export function removeRecent(list: RecentPlan[], path: string): RecentPlan[] {
  return list.filter((p) => p.path !== path);
}

