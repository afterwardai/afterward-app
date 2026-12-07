import type { Summary } from "./types";

const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** Real data from the Rust core inside the app. In a plain browser (pnpm dev) a labelled sample, so the UI can still be worked on. */
export async function todaySummary(days: number): Promise<{ data: Summary; sample: boolean }> {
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
export async function call<T>(module: string, method: string, args?: unknown, sample?: () => T): Promise<{ data: T; sample: boolean }> {
  if (inTauri) {
    const { invoke } = await import("@tauri-apps/api/core");
    return { data: await invoke<T>("call", { module, method, args: args ?? null }), sample: false };
  }
  if (!sample) throw new Error(`${module}.${method} needs the desktop app (pnpm tauri dev)`);
  return { data: sample(), sample: true };
}
