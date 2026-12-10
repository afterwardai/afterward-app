// Realistic fixtures for `pnpm dev` in a plain browser. The desktop app never uses these.
import type { AdvisorData, ContextData, CostData, EnergyRow, FindingsData, MachineData, ReliabilityData, SpeedData } from "./types";
import { SAMPLE_ROWS } from "../traces/sample";

// A sample item opens the sample session with the same title, so links work in the browser preview.
const fileOf = (title: string) => (SAMPLE_ROWS.find((x) => x.title.startsWith(title)) ?? SAMPLE_ROWS[0]).id;

const r = (i: number, k: number) => { const x = Math.sin(i * 12.9898 + k * 78.233) * 43758.5453; return x - Math.floor(x); };
const dayISO = (ago: number) => { const d = new Date(); d.setDate(d.getDate() - ago); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`; };
const lastDays = (n: number) => Array.from({ length: n }, (_, i) => dayISO(n - 1 - i));

export function costSample(days: number, agent: string | null): CostData {
  const daily = lastDays(days).map((date, i) => {
    const claude = 20 + r(i, 1) * 60, codex = r(i, 2) > 0.5 ? 4 + r(i, 3) * 14 : 0, oc = r(i, 4) > 0.7 ? 8 + r(i, 5) * 20 : 0;
    const by_agent: Record<string, number> = agent ? { [agent]: agent === "claude" ? claude : agent === "codex" ? codex : oc } : { claude, codex, opencode: oc };
    const total = Object.values(by_agent).reduce((a, b) => a + b, 0);
    return { date, cost: total, tokens: Math.round(total * 2_400_000), by_agent, by_family: { Sonnet: total * 0.62, Opus: total * 0.25, "GPT-5": total * 0.13 } };
  });
  const total = daily.reduce((a, d) => a + d.cost, 0), today = daily[daily.length - 1].cost;
  const parts = { input: total * 0.12, output: total * 0.31, cache_read: total * 0.34, cache_write: total * 0.23 };
  const m = (id: string, label: string, ag: string, share: number, s: number) => ({ id: `${ag}|${id}`, model: id, label, agent: ag, agent_name: ag === "claude" ? "Claude Code" : ag === "codex" ? "Codex" : "OpenCode", sessions: s, tokens: Math.round(total * share * 2_400_000), cost: total * share, parts: { input: total * share * 0.12, output: total * share * 0.31, cache_read: total * share * 0.34, cache_write: total * share * 0.23 } });
  return {
    days, agent, has_usage: true,
    agents: [{ id: "claude", name: "Claude Code", rows: 8200, sessions: 140 }, { id: "codex", name: "Codex", rows: 40, sessions: 12 }, { id: "opencode", name: "OpenCode", rows: 900, sessions: 21 }],
    today, yesterday: daily[daily.length - 2]?.cost ?? 0, total, tokens: Math.round(total * 2_400_000), sessions: Math.round(days * 3.4), cache_rate: 91, cache_saved: total * 3.1,
    month_to_date: total * 0.8, projected_month: total * 1.3, daily, parts, token_parts: { input: 4_200_000, output: 3_100_000, cache_read: Math.round(total * 1_500_000), cache_write: 5_400_000 },
    models: [m("claude-sonnet-5-5", "Claude Sonnet 5.5", "claude", 0.52, 90), m("claude-opus-5", "Claude Opus 5", "claude", 0.27, 31), m("gpt-5-codex", "GPT-5 Codex", "codex", 0.11, 12), m("anthropic/claude-sonnet-5-5", "Claude Sonnet 5.5", "opencode", 0.08, 21), m("claude-haiku-4-5", "Claude Haiku 4.5", "claude", 0.02, 40)],
    projects: [{ name: "api-server", cost: total * 0.4, tokens: 90_000_000 }, { name: "web-app", cost: total * 0.27, tokens: 61_000_000 }, { name: "mobile-app", cost: total * 0.2, tokens: 44_000_000 }, { name: "docs-site", cost: total * 0.06, tokens: 12_000_000 }],
    families: [{ name: "Sonnet", cost: total * 0.6, tokens: 1 }, { name: "Opus", cost: total * 0.27, tokens: 1 }, { name: "GPT-5", cost: total * 0.13, tokens: 1 }],
    top_sessions: [
      { file: fileOf("Refactor billing webhooks for idempotency"), title: "Refactor billing webhooks for idempotency", agent: "claude", agent_name: "Claude Code", project: "api-server", cost: 41.2, tokens: 96_000_000, last: new Date(Date.now() - 3600e3).toISOString() },
      { file: fileOf("Migrate the queue to durable storage"), title: "Migrate the queue to durable storage", agent: "claude", agent_name: "Claude Code", project: "api-server", cost: 28.7, tokens: 71_000_000, last: new Date(Date.now() - 20 * 3600e3).toISOString() },
      { file: fileOf("Fix the flaky CI on Windows"), title: "Fix the flaky CI on Windows", agent: "codex", agent_name: "Codex", project: "web-app", cost: 9.4, tokens: 12_000_000, last: new Date(Date.now() - 52 * 3600e3).toISOString() },
    ],
    codex: { primary_pct: 34, primary_resets: new Date(Date.now() + 3 * 3600e3).toISOString(), weekly_pct: 72, weekly_resets: new Date(Date.now() + 2 * 86400e3).toISOString() },
  };
}
export const csvSample = (days: number) => ({ filename: `afterward-cost-${days}d-sample.csv`, rows: 2, csv: "date,agent,model,project,sessions,input_tokens,output_tokens,cache_read_tokens,cache_write_tokens,cost_usd\n2026-12-05,Claude Code,claude-sonnet-5-5,api-server,3,1200,88000,9100000,410000,12.4400\n" });

const kpi = (id: string, label: string, value: number, prev: number, change: number | null, good: boolean | null, series: number[] | null = null, note?: string) => ({ id, label, value, prev, change, good, series, note });

export function speedSample(days: number): SpeedData {
  const s = (k: number) => lastDays(days).map((_, i) => 40 + r(i, k) * 90);
  return {
    days, sessions: 41, prev_sessions: 38, enough: true, session_median: 760, session_prev: 1340, total_seconds: 190_000,
    phases: [{ id: "thinking", label: "Thinking", seconds: 18_000, share: 0.09 }, { id: "writing", label: "Writing", seconds: 45_000, share: 0.24 }, { id: "tools", label: "Running tools", seconds: 70_000, share: 0.37 }, { id: "waiting", label: "Waiting on you", seconds: 57_000, share: 0.3 }],
    compare: [
      { label: "First edit", now: 200, prev: 299, n: 27, prev_n: 52, change: -33, good: true }, { label: "Typical turn", now: 49, prev: 73, n: 985, prev_n: 1700, change: -33, good: true },
      { label: "Slowest 5% of turns", now: 835, prev: 883, n: 985, prev_n: 1700, change: -5, good: true }, { label: "Session time", now: 760, prev: 1340, n: 64, prev_n: 102, change: -43, good: true },
    ],
    kpis: [kpi("first_edit", "First edit", 200, 299, -33, true, s(1)), kpi("turn", "Turn time", 49, 73, -33, true, s(2)), kpi("session", "Session", 760, 1340, -43, true, s(3)), kpi("speed", "Output speed", 126, 160, -21, false), kpi("prompts", "Prompts a day", 146, 257, -43, false, s(4))],
    slowest: [
      { file: fileOf("Refactor billing webhooks for idempotency"), text: "Refactor billing webhooks for idempotency", project: "api-server", turns: 90, seconds: 3000, at: new Date().toISOString() },
      { file: fileOf("Migrate the queue to durable storage"), text: "Migrate the queue to durable storage", project: "api-server", turns: 121, seconds: 2900, at: new Date().toISOString() },
      { file: fileOf("Index orders by customer and status"), text: "Index orders by customer and status", project: "web-app", turns: 64, seconds: 1700, at: new Date().toISOString() },
    ],
    histogram: [{ label: "under 30 s", lo: 0, count: 382 }, { label: "30 s to 1 min", lo: 30, count: 152 }, { label: "1 to 2 min", lo: 60, count: 125 }, { label: "2 to 5 min", lo: 120, count: 161 }, { label: "5 to 10 min", lo: 300, count: 92 }, { label: "10 to 20 min", lo: 600, count: 45 }, { label: "over 20 min", lo: 1200, count: 28 }],
    turn_p50: 49, turn_p95: 835, turns: 985, wait_seconds: 57_000, dates: lastDays(days),
  };
}

export function reliabilitySample(days: number): ReliabilityData {
  return {
    days, sessions: 41, enough: true, dates: lastDays(days), kinds: ["Shell commands", "Other tools", "Declined by you", "API errors"],
    kpis: [kpi("failed", "Failed tool calls", 0.02, 0.03, -33, true, null, "1,061 of 54,246"), kpi("loops", "Loops caught", 9, 12, -25, true, null, "same failure repeated"), kpi("denied", "Declined by you", 45, 38, 18, false, null, "commands and edits"),
      kpi("hooks", "Hook failures", 0, 2, null, null, null, "of 5,271 runs"), kpi("api", "API errors", 134, 80, 68, false, null, "including retries"), kpi("commands", "Commands that failed", 21, 19, 11, false, null, "different commands")],
    per_day: lastDays(days).map((_, i) => [Math.round(r(i, 1) * 12), Math.round(r(i, 2) * 8), Math.round(r(i, 3) * 6), Math.round(r(i, 4) * 3)]), totals: [96, 66, 45, 134],
    loops: [{ file: fileOf("Add retry"), what: "Re-ran the same failing command 7 times", detail: "cargo test billing::retry_exhausts_after_five", count: 7, session: "Add retry with backoff to the billing webhook handler" }, { file: fileOf("Refactor billing"), what: "Edited the same file 6 times in a row", detail: "src/billing/retry.rs", count: 6, session: "Refactor billing webhooks" }],
    commands: [{ command: "sleep", runs: 264, fail_pct: 52 }, { command: "cargo test", runs: 120, fail_pct: 18 }, { command: "npm run build", runs: 44, fail_pct: 9 }],
  };
}

export function contextSample(days: number): ContextData {
  const curve = (k: number, top: number) => Array.from({ length: 40 }, (_, i) => Math.min(1, (0.08 + (i / 40) * top) * (1 + r(i, k) * 0.03)));
  return {
    days, sessions: 41, enough: true,
    kpis: [kpi("peak", "Typical peak context", 188_000, 150_000, 25, false, null, "tokens in one request"), kpi("big", "Sessions over 150K", 28, 21, 33, false, null, "of the sessions in range"), kpi("compactions", "Compactions", 6, 4, 50, false, null, "old turns summarized")],
    cache_hit_pct: 97, cache_saved: 13270, big_context: 28,
    peak_histogram: [{ label: "under 25K", lo: 0, count: 2 }, { label: "25K to 50K", lo: 25000, count: 3 }, { label: "50K to 100K", lo: 50000, count: 5 }, { label: "100K to 150K", lo: 100000, count: 6 }, { label: "150K to 200K", lo: 150000, count: 12 }, { label: "over 200K", lo: 200000, count: 16 }],
    curves: [{ file: fileOf("Refactor billing webhooks"), title: "Refactor billing webhooks", project: "api-server", values: curve(1, 0.9), peak: 366_000 }, { file: fileOf("Migrate the queue"), title: "Migrate the queue", project: "api-server", values: curve(2, 0.7), peak: 280_000 }, { file: fileOf("Fix pagination"), title: "Fix pagination", project: "web-app", values: curve(3, 0.45), peak: 170_000 }],
    cache: [{ agent: "claude", name: "Claude Code", hit_pct: 98, saved: 10187, prompt_tokens: 2_777_000_000 }, { agent: "opencode", name: "OpenCode", hit_pct: 97, saved: 3022, prompt_tokens: 965_000_000 }, { agent: "codex", name: "Codex", hit_pct: 71, saved: 61, prompt_tokens: 44_000_000 }],
    habits: [{ id: "idle", title: "Replying after more than 5 minutes", why: "The prompt cache has usually expired, so the next turn pays full price.", count: 1357 }, { id: "switch", title: "Switching model inside a session", why: "A different model starts with an empty cache.", count: 14 }, { id: "compact", title: "Running until the context is compacted", why: "The session got long enough that old turns had to be summarized.", count: 6 }],
  };
}

export const findingsSample = (): FindingsData => ({
  dismissed: 0, sessions: 120, traces_ready: true,
  summaries: { spent_week: 1994, median_turn: 71, fail_rate: 0.0196, tool_calls: 54_246, big_context: 51 },
  tips: [
    { group: "agent", title: "Refactor: try Codex", body: "Its median session cost $1.10 against $2.40 with Claude Code, over 6 and 11 sessions.", save: "about $14 a month", action: "See the comparison", goto: { area: "insights", page: "advisor" }, value: "$14", caption: "a month", fraction: 0.54, why: "Median cost per session, by kind of task, over your last 30 days." },
    { group: "harness", title: "2 MCP servers were never called", body: "No Claude Code session used elevenlabs, liquid in 30 days. Each server's tool list is sent with every request.", save: null, action: "Open MCP servers", goto: { area: "agents", page: "mcp" }, value: "0 calls", caption: "in 30 days", fraction: 0.03, why: "Each server's tool list is sent with every request, used or not." },
    { group: "harness", title: "sleep fails 52% of the time", body: "138 of 264 runs failed. Fixing it once helps every session.", save: null, action: "See what fails", goto: { area: "insights", page: "reliability" }, value: "52%", caption: "fail rate", fraction: 0.52, why: "Failed runs are counted per command." },
    { group: "habit", title: "51 sessions passed 150K tokens", body: "Every reply in a long session re-sends its whole history. Starting a fresh session sooner costs less.", save: null, action: "See context use", goto: { area: "insights", page: "context" }, value: "77%", caption: "of sessions", fraction: 0.77, why: "Based on the largest context each session reached." },
  ],
});

export const advisorSample = (): AdvisorData => ({
  agents: ["claude:Claude Code", "codex:Codex", "pi:Pi", "opencode:OpenCode", "goose:Goose", "cursor:Cursor", "grok:Grok", "gemini:Gemini", "aider:Aider"].map((x) => ({ id: x.split(":")[0], name: x.split(":")[1] })),
  min_sessions: 5, sessions: 120, monthly: 14,
  rows: [
    { kind: "Fix a bug", total: 30, cells: { claude: { n: 22, cost: 1.8, minutes: 14 }, codex: { n: 8, cost: 0.9, minutes: 18 } }, best: "codex", tip: "Try Codex. About $0.90 cheaper a session.", saving: 19.8 },
    { kind: "Refactor", total: 17, cells: { claude: { n: 11, cost: 2.4, minutes: 31 }, codex: { n: 6, cost: 1.1, minutes: 35 } }, best: "codex", tip: "Try Codex. About $1.30 cheaper a session.", saving: 14.3 },
    { kind: "Write tests", total: 9, cells: { claude: { n: 9, cost: 0.7, minutes: 9 } }, best: null, tip: "Too little history to compare agents", saving: 0 },
  ],
  harness: [
    { name: "github", what: "MCP server · Claude Code · All projects", usage: "34 calls", status: "In use", tone: "blue" },
    { name: "elevenlabs", what: "MCP server · Claude Code · All projects", usage: "0 calls", status: "Unused in 30 days", tone: "amber" },
    { name: "filesystem", what: "MCP server · Codex · All projects", usage: "–", status: "Not measured", tone: "gray" },
    { name: "frontend-design", what: "Skill · Claude Code", usage: "8 loads", status: "In use", tone: "blue" },
    { name: "prettier --check \"$FILE\"", what: "Hook · PostToolUse · Edit|Write", usage: "212 runs", status: "Failed 4 times", tone: "amber" },
  ],
});

export const machineSample = (): MachineData => {
  const g = (name: string, procs: number, gb: number, cpu: number, dev = false, agent = false) => ({ name, pids: Array.from({ length: procs }, (_, i) => i + 1), rss: gb * 2 ** 30, cpu, dev, agent });
  const groups = [g("rustc", 4, 1.8, 380, true), g("claude", 11, 0.9, 11, true, true), g("Google Chrome", 35, 0.6, 22), g("node", 27, 0.8, 125, true), g("Claude", 42, 0.6, 18, true, true), g("OrbStack", 2, 0.8, 19, true), g("Slack", 8, 0.5, 3)];
  return {
    machine: { model: "MacBook Pro", chip: "Apple M5 Pro", cores: 18, memory: 24 * 2 ** 30, os: "macOS 26.5", uptime: 5 * 86400 + 4 * 3600 },
    snapshot: { cpu_total: 0.42, cores: [0.7, 0.5, 0.6, 0.4, 0.38, 0.29, 0.31, 0.22, 0.18, 0.41, 0.35, 0.27], load: [4.8, 4.1, 3.9], mem_total: 24 * 2 ** 30, mem_used: 17 * 2 ** 30, mem_available: 6 * 2 ** 30, swap_used: 3.8 * 2 ** 30, swap_total: 4 * 2 ** 30, pressure: 2, disk_total: 994e9, disk_used: 380e9, net_down: 3.2e6, net_up: 4.1e5, battery: { level: 0.78, charging: false, on_ac: false, minutes_remaining: 412, cycles: 187, health_percent: 91, temperature_c: 31.4 } },
    health: { score: 68, reason: "Swap heavy", tips: [{ text: "Memory is overcommitted. Google Chrome (1.7 GB) holds the most. Quit apps you aren't using.", action: null, goto: null }, { text: "Free space is under 15%.", action: "Find what to clean", goto: ["cleanup", "disk"] }] }, groups,
    agents: { running: 53, rss: 1.5 * 2 ** 30, cpu: 29, mem_share: 0.06, by_agent: groups.filter((x) => x.agent) }, energy_supported: true,
  };
};
export const energySample = (): EnergyRow[] => [{ name: "rustc", power: 151, cpu: 151, agent: false, dev: true }, { name: "node", power: 38, cpu: 38, agent: false, dev: true }, { name: "OrbStack", power: 26, cpu: 25, agent: false, dev: true }, { name: "Claude", power: 11, cpu: 11, agent: true, dev: true }, { name: "claude", power: 10.9, cpu: 10.8, agent: true, dev: true }];
