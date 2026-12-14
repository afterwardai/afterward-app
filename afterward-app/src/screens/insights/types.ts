// Mirrors afterward-core::insights (views.rs, advice.rs, machine.rs). Keep the two in step.
export interface AgentInfo { id: string; name: string; rows?: number; sessions?: number }
export interface Parts { input: number; output: number; cache_read: number; cache_write: number }
export interface DayCost { date: string; cost: number; tokens: number; by_agent: Record<string, number>; by_family: Record<string, number> }
export interface ModelRow { id: string; model: string; label: string; agent: string; agent_name: string; sessions: number; tokens: number; cost: number; parts: Parts }
export interface TopSession { file: string; title: string; agent: string; agent_name: string; project: string; cost: number; tokens: number; last: string }
export interface CodexLimits { primary_pct: number; primary_resets: string; weekly_pct: number; weekly_resets: string }
export interface CostData {
  days: number; agent: string | null; has_usage: boolean; agents: AgentInfo[];
  today: number; yesterday: number; total: number; tokens: number; sessions: number; cache_rate: number | null; cache_saved: number;
  month_to_date: number; projected_month: number; daily: DayCost[]; parts: Parts; token_parts: Parts;
  models: ModelRow[]; projects: { name: string; cost: number; tokens: number }[]; families: { name: string; cost: number; tokens: number }[];
  top_sessions: TopSession[]; codex: CodexLimits | null;
}
export interface CsvExport { filename: string; csv: string; rows: number }

export interface Kpi { id: string; label: string; value: number; prev?: number | null; change: number | null; good: boolean | null; series?: number[] | null; note?: string; ratio?: number | null }
export interface Compare { label: string; now: number; prev: number | null; n: number; prev_n: number; change: number | null; good: boolean | null }
export interface Bucket { label: string; lo: number; count: number }
export interface SpeedData {
  days: number; sessions: number; prev_sessions: number; enough: boolean; session_median: number; session_prev: number; total_seconds: number;
  phases: { id: string; label: string; seconds: number; share: number }[]; compare: Compare[]; kpis: Kpi[];
  slowest: { file: string; text: string; project: string; turns: number; seconds: number; at: string }[];
  histogram: Bucket[]; turn_p50: number; turn_p95: number; turns: number; wait_seconds: number; dates: string[];
}
export interface ReliabilityData {
  days: number; sessions: number; enough: boolean; dates: string[]; kpis: Kpi[]; kinds: string[]; per_day: number[][]; totals: number[];
  loops: { file: string; what: string; detail: string; count: number; session: string }[]; commands: { command: string; runs: number; fail_pct: number }[];
}
export interface FootprintStart { runs: number; first_median: number; resent_pct: number | null }
export interface FootprintShare { name: string; chars: number; share: number; reading: boolean }
export interface Suggestion { id: string; title: string; body: string; figure: string; caption: string; link: { label: string; area: string; page: string } | null }
export interface Footprint {
  agent: string; name: string; suggestions: Suggestion[];
  main: FootprintStart; subagents: FootprintStart; compactions: number; past_400k: number;
  peak_median: number; peaks: number[]; curves: { file: string; title: string; project: string; values: number[]; peak: number }[];
  habits: { idle_replies: number | null; model_switches: number | null }; cache: { hit_pct: number; saved: number } | null;
  tools: FootprintShare[]; tool_chars: number; bash: FootprintShare[]; bash_chars: number;
  skills: { installed: number; unused: { name: string; scope: string; plugin: string | null; used_elsewhere?: boolean }[] };
  files: { path: string; bytes: number; lines: number; est_tokens: number; copies: number }[]; file_count: number;
}
export interface ContextData { days: number; footprint: { agents: Footprint[]; unmeasured: string[] } }
export interface Tip { group: "agent" | "harness" | "habit"; title: string; body: string; save: string | null; action: string; goto: { area: string; page: string }; value: string; caption: string; fraction: number; why: string }
export interface FindingsData {
  tips: Tip[]; dismissed: number; sessions: number; traces_ready: boolean;
  summaries: { spent_week: number; median_turn: number; fail_rate: number | null; tool_calls: number; big_context: number };
}
export interface AdvisorCell { n: number; cost: number; minutes: number }
export interface AdvisorRow { kind: string; total: number; cells: Record<string, AdvisorCell>; best: string | null; tip: string; saving: number }
export interface HarnessRow { name: string; what: string; usage: string; status: string; tone: "blue" | "amber" | "gray" }
export interface AdvisorData { agents: AgentInfo[]; min_sessions: number; sessions: number; monthly: number; rows: AdvisorRow[]; harness: HarnessRow[] }

export interface Group { name: string; pids: number[]; rss: number; cpu: number; dev: boolean; agent: boolean }
export interface Battery { level: number; charging: boolean; on_ac: boolean; minutes_remaining: number | null; cycles: number | null; health_percent: number | null; temperature_c: number | null }
export interface MachineData {
  machine: { model: string; chip: string; cores: number; memory: number; os: string; uptime: number };
  snapshot: { cpu_total: number; cores: number[]; load: [number, number, number]; mem_total: number; mem_used: number; mem_available: number; swap_used: number; swap_total: number; pressure: number; disk_total: number; disk_used: number; net_down: number; net_up: number; battery: Battery | null };
  health: { score: number; reason: string; tips: { text: string; action: string | null; goto: [string, string] | null }[] };
  groups: Group[];
  agents: { running: number; rss: number; cpu: number; mem_share: number; by_agent: Group[] };
  energy_supported: boolean;
}
export interface EnergyRow { name: string; power: number; cpu: number; agent: boolean; dev: boolean }
export interface QuitResult { name: string; processes: number; quit: number; dry_run: boolean }
