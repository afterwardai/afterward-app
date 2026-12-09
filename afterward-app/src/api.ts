import type { Summary } from "./types";

const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

// What was read last is shown at once while a fresh reading is on the way.

/** Reads that may be shown again from memory. Never a preview of a removal, nor a list of running processes that has a Stop button. */
const KEEP = new Set([
  "today_summary", "limits.status",
  "traces.history", "traces.timeline", "traces.detail", "traces.prompts", "traces.logs",
  "insights.findings", "insights.cost", "insights.speed", "insights.reliability", "insights.context", "insights.advisor",
  "agents.tools", "agents.tool_detail", "agents.budgets", "agents.skills", "agents.mcp", "agents.hooks", "agents.versions",
  "disk.scan", "disk.storage", "disk.categories", "disk.map", "disk.history", "disk.sources", "disk.startup", "disk.rules",
  "library.folders", "library.files_large", "library.apps_scan", "library.models_scan", "library.docker_scan",
]);
/** Slow enough to be worth keeping across restarts, and to share when one is already being read. */
const SLOW = new Set(["today_summary", "insights.findings", "agents.versions", "disk.sources", "disk.map", "library.folders", "library.files_large", "library.apps_scan", "library.models_scan"]);

const seen = new Map<string, unknown>();
const running = new Map<string, Promise<unknown>>();
let capture: string[] | null = null;
let forced = false;

/** Starts `load` and says which remembered reading stands for it, if exactly one does. `fresh` refuses to join a reading already under way. */
export function read<T>(load: () => T, fresh = false): [T, string | null] {
  capture = []; forced = fresh;
  try { const out = load(); return [out, capture.length === 1 ? capture[0] : null]; }
  finally { capture = null; forced = false; }
}

export function remembered<T>(key: string): T | undefined {
  if (seen.has(key)) return seen.get(key) as T;
  try { const s = localStorage.getItem("read:" + key); return s ? (JSON.parse(s) as T) : undefined; } catch { return undefined; }
}

function keep(name: string, key: string, value: { data: unknown; sample: boolean }) {
  seen.delete(key); seen.set(key, value);
  if (seen.size > 40) seen.delete(seen.keys().next().value!);
  if (!SLOW.has(name) || value.sample) return;
  try { const s = JSON.stringify(value); if (s.length < 300_000) localStorage.setItem("read:" + key, s); } catch { /* full: memory still has it */ }
}

function through<R extends { data: unknown; sample: boolean }>(name: string, args: unknown, run: () => Promise<R>): Promise<R> {
  const key = `${name}:${JSON.stringify(args ?? null)}`;
  if (KEEP.has(name)) capture?.push(key);
  const shared = SLOW.has(name);
  if (shared && !forced && running.has(key)) return running.get(key) as Promise<R>;
  const p = run().then((r) => { if (KEEP.has(name)) keep(name, key, r); return r; });
  if (shared) {
    running.set(key, p);
    const done = () => { if (running.get(key) === p) running.delete(key); };
    p.then(done, done);
  }
  return p;
}

/** Real data from the Rust core inside the app. In a plain browser (pnpm dev) a labelled sample, so the UI can still be worked on. */
export function todaySummary(days: number): Promise<{ data: Summary; sample: boolean }> {
  return through("today_summary", { days }, () => readToday(days));
}

async function readToday(days: number): Promise<{ data: Summary; sample: boolean }> {
  if (inTauri) {
    const { invoke } = await import("@tauri-apps/api/core");
    return { data: await invoke<Summary>("today_summary", { days }), sample: false };
  }
  const now = Date.now();
  const s = (i: number, title: string, project: string, mins: number, tin: number, tout: number) => ({ id: `s${i}`, file: `s${i}.jsonl`, agent: "Claude Code", project, title, last: new Date(now - mins * 60_000).toISOString(), tokens_in: tin, tokens_out: tout, cache_read: tin * 6 });
  const k = days === 1 ? 0.2 : days / 7; // sample figures grow with the range
  const points = days === 1 ? 24 : days;
  return {
    sample: true,
    data: {
      recent: [s(1, "Add retry with backoff to the billing webhook handler", "api-server", 4, 410_000, 38_000), s(2, "Why does billing::retry loop on the 6th attempt?", "api-server", 52, 220_000, 21_000), s(3, "Refactor TodayHome into smaller views", "web-app", 140, 900_000, 64_000)],
      sessions: Math.round(14 * k), today_sessions: 3, tokens_in: 6_200_000 * k, tokens_out: 410_000 * k, cache_read: 31_000_000 * k,
      tokens_series: Array.from({ length: points }, (_, i) => [.4, .7, .5, 1, .8, .3, .9][i % 7] * 1_200_000),
      system: { memory_total: 64e9, memory_used: 47e9, disk_total: 994e9, disk_free: 612e9, agents_running: 4, agents_rss: 1.1e9 },
      attention: [{ id: "memory", tone: "amber", title: "Memory is 73% in use", subtitle: "4 agents running", why: "A local model plus agents can push the Mac into swap, which makes every call slower. Stop an idle agent or use a smaller model.", action: "See agents", goto: "agents" }],
      rules: [{ id: "build", name: "Clear old build folders", detail: "Runs when free space is below 60 GB", enabled: false, next: null }, { id: "merged", name: "Clean merged workspaces", detail: "Asks first when a workspace holds more than 5 GB", enabled: false, next: null }],
      has_logs: true,
    },
  };
}

/** Call a Rust module method. In a plain browser (pnpm dev) `sample` is returned instead, so the UI can be worked on. */
export function call<T>(module: string, method: string, args?: unknown, sample?: () => T): Promise<{ data: T; sample: boolean }> {
  return through(`${module}.${method}`, args, () => invokeCall<T>(module, method, args, sample));
}

async function invokeCall<T>(module: string, method: string, args?: unknown, sample?: () => T): Promise<{ data: T; sample: boolean }> {
  if (inTauri) {
    const { invoke } = await import("@tauri-apps/api/core");
    return { data: await invoke<T>("call", { module, method, args: args ?? null }), sample: false };
  }
  if (!sample) throw new Error(`${module}.${method} needs the desktop app (pnpm tauri dev)`);
  return { data: sample(), sample: true };
}
