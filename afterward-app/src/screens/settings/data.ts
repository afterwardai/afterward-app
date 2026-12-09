// Shapes returned by afterward-core `settings.*` (crates/afterward-core/src/settings) and samples for the browser.
import { useCallback, useEffect, useState } from "react";
import { call } from "../../api";
import { applyAppearance, rememberUnits, type Look, type Units } from "./appearance";

export interface Prefs {
  appearance: Look; units: Units; onboarded: boolean; tools_enabled: string[] | null; tools_seen: string[]; repo_roots: string[] | null;
  notify: boolean; notify_agents: boolean; digest_enabled: boolean; rules_notify: boolean; last_digest_week: string; alerts_paused_until: number;
  guard_floor_gb: number; guard_rate_gb: number; vault_days: number; stale_days: number; reclaim_delete_now: boolean; keep_folders: string[];
  scan_every_hours: number; scan_on_battery: boolean; notify_min_gb: number; show_menu_bar: boolean; menu_bar_content: "safe" | "spend" | "icon"; show_dock_icon: boolean;
  launch_at_login: boolean; budget_daily: number; budget_weekly: number; agent_budgets: Record<string, number>;
}
export const samplePrefs = (): Prefs => ({
  appearance: "light", units: "decimal", onboarded: true, tools_enabled: ["claude", "codex"], tools_seen: ["claude", "codex"], repo_roots: ["/Users/you/Developer"],
  notify: true, notify_agents: true, digest_enabled: true, rules_notify: true, last_digest_week: "", alerts_paused_until: 0,
  guard_floor_gb: 50, guard_rate_gb: 10, vault_days: 30, stale_days: 14, reclaim_delete_now: true, keep_folders: [],
  scan_every_hours: 6, scan_on_battery: true, notify_min_gb: 20, show_menu_bar: true, menu_bar_content: "safe", show_dock_icon: true, launch_at_login: false,
  budget_daily: 20, budget_weekly: 100, agent_budgets: { claude: 25 },
});
export interface Root { path: string; repos: number }
export const sampleRoots = (): Root[] => [{ path: "/Users/you/Developer", repos: 24 }, { path: "/Users/you/code", repos: 3 }];
export interface DataInfo { dir: string; bytes: number; prefs_file: string; quarantine: string; reads: { label: string; path: string; exists: boolean }[] }
export const sampleData = (): DataInfo => ({ dir: "/Users/you/Library/Application Support/Afterward", bytes: 2_400_000, prefs_file: "/Users/you/Library/Application Support/Afterward/prefs.json", quarantine: "/Users/you/Library/Application Support/Afterward/SkillQuarantine",
  reads: [{ label: "Claude Code sessions", path: "/Users/you/.claude/projects", exists: true }, { label: "Claude Code settings", path: "/Users/you/.claude/settings.json", exists: true }, { label: "Claude Code MCP servers", path: "/Users/you/.claude.json", exists: true }, { label: "Codex sessions", path: "/Users/you/.codex/sessions", exists: true }, { label: "Codex settings", path: "/Users/you/.codex/config.toml", exists: false }, { label: "Shared skills", path: "/Users/you/.agents/skills", exists: true }] });
export interface NotifyState { paused: boolean; paused_until: number; digest_due: boolean; week_id: string }

/** Preferences with optimistic updates. `set` writes through the Rust core, which validates and returns the saved values. */
export function usePrefs() {
  const [prefs, setPrefs] = useState<Prefs | null>(null);
  const [sample, setSample] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    call<Prefs>("settings", "get", undefined, samplePrefs).then((r) => { if (live) { setPrefs(r.data); setSample(r.sample); } }).catch((e) => live && setError(String(e)));
    return () => { live = false; };
  }, []);
  const set = useCallback(async (patch: Partial<Prefs>) => {
    setPrefs((p) => (p ? { ...p, ...patch } : p));
    if (patch.appearance) applyAppearance(patch.appearance);
    if (patch.units) rememberUnits(patch.units);
    try {
      const r = await call<Prefs>("settings", "set_many", { values: patch }, () => ({ ...samplePrefs(), ...patch }));
      setPrefs(r.data); setError(null);
    } catch (e) { setError(String(e)); call<Prefs>("settings", "get", undefined, samplePrefs).then((r) => setPrefs(r.data)); }
  }, []);
  return { prefs, set, sample, error };
}
