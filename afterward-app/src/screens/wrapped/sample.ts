import type { Month, Share } from "./types";

const share = (name: string, tokens: number, cost: number, sessions: number): Share => ({ name, tokens, cost, sessions });

/** Invented figures, for the browser preview only. */
function month(key: string, length: number, k: number, extra: Partial<Month> = {}): Month {
  const days = Array.from({ length }, (_, i) => {
    const w = [0.9, 1, 0.7, 1.2, 0.8, 0.15, 0.3][i % 7] * (i % 11 === 4 ? 1.8 : 1) * k;
    return { tokens: Math.round(21e6 * w), cost: 14 * w, seconds: Math.round(8200 * w) };
  });
  const sum = (f: (d: (typeof days)[number]) => number) => days.reduce((a, d) => a + f(d), 0);
  const total = sum((d) => d.tokens), cost = sum((d) => d.cost);
  return {
    month: key, sessions: Math.round(164 * k), prompts: Math.round(940 * k), active_days: days.filter((d) => d.tokens > 0).length,
    agent_seconds: sum((d) => d.seconds), days,
    hours: [1, 0, 0, 0, 0, 0, 0, 1, 3, 6, 8, 7, 3, 5, 9, 10, 8, 6, 4, 3, 5, 7, 5, 2].map((h) => h * 1900 * k),
    tokens: { input: Math.round(total * 0.04), output: Math.round(total * 0.03), cache_read: Math.round(total * 0.86), cache_write: Math.round(total * 0.07) },
    cost, cache_saved: cost * 1.7,
    agents: [share("Claude Code", total * 0.78, cost * 0.82, Math.round(121 * k)), share("Codex", total * 0.17, cost * 0.14, Math.round(32 * k)), share("Pi", total * 0.05, cost * 0.04, Math.round(11 * k))],
    models: [share("Claude Opus 5.5", total * 0.46, cost * 0.61, 70), share("Claude Sonnet 5.5", total * 0.32, cost * 0.21, 62), share("GPT-5 Codex", total * 0.17, cost * 0.14, 32), share("Claude Haiku 5.5", total * 0.05, cost * 0.04, 21)],
    projects: [share("api-server", total * 0.41, cost * 0.44, 61), share("web-app", total * 0.27, cost * 0.25, 48), share("billing-worker", total * 0.18, cost * 0.19, 27), share("mobile", total * 0.09, cost * 0.08, 19), share("docs-site", total * 0.05, cost * 0.04, 9)],
    tools: [["Bash", 4210], ["Read", 3380], ["Edit", 2105], ["Grep", 960], ["mcp__linear__get_issue", 310], ["Write", 280]].map(([name, calls]) => ({ name: name as string, calls: Math.round((calls as number) * k) })),
    tool_calls: Math.round(11_600 * k), tool_errors: Math.round(412 * k),
    longest_run: { seconds: 6_840 * Math.min(1, k + 0.2), date: `${key}-12`, project: "billing-worker", prompt: "Migrate the billing worker to the new retry queue, keep the old path behind a flag, and do not stop until the integration tests pass." },
    context: { start_tokens: 31_400, peak_tokens: 186_000, compactions: Math.round(23 * k), heaviest_tool: "Read", heaviest_share: 0.46 },
    cleanup: { bytes: Math.round(48.6e9 * k), runs: Math.max(1, Math.round(7 * k)), items: Math.round(212 * k), best_day: `${key}-08`, best_day_bytes: Math.round(21.3e9 * k), kinds: [{ name: "build folders", bytes: 29e9 * k }, { name: "workspaces", bytes: 12.4e9 * k }, { name: "caches", bytes: 5.9e9 * k }, { name: "transcripts", bytes: 1.3e9 * k }] },
    logs_from: "2026-10-19", counted_through: `${key}-${String(length).padStart(2, "0")}`, in_progress: false, partial: false,
    ...extra,
  };
}

export const sampleMonths = (): Month[] => {
  const dec = month("2026-12", 31, 0.5, { in_progress: true, counted_through: "2026-12-15" });
  dec.days = dec.days.map((d, i) => (i < 15 ? d : { tokens: 0, cost: 0, seconds: 0 }));
  dec.active_days = 15;
  const oct = month("2026-10", 31, 0.3, { partial: true, logs_from: "2026-10-19" });
  oct.days = oct.days.map((d, i) => (i >= 18 ? d : { tokens: 0, cost: 0, seconds: 0 }));
  oct.active_days = 13;
  return [dec, month("2026-11", 30, 1), oct];
};
