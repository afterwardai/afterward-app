// Mirrors afterward-core::traces (history.rs, detail.rs, lists.rs, live.rs). Keep the two in step.
export interface Note { starred: boolean; verdict: number; tags: string[]; text: string }
export interface Outcome { label: string; tone: string }
/** `state` is "OPEN", "MERGED", "CLOSED", or empty when GitHub has not answered. */
export interface Pr { number: number; url: string; state: string }
export interface Made { prs: Pr[]; commits: number; pushed: boolean }
export interface TraceFacts {
  prompts: number; tool_calls: number; tool_errors: number; edits: number; files: number; peak_context: number; loops: number; compactions: number;
  active_seconds: number; wait_seconds: number; last_text: string; loop_note: string | null; top_files: [string, number][];
}
export interface SessionRow {
  id: string; session_id: string; agent: string; title: string; cwd: string; project: string; branch: string; first: string; last: string;
  cost: number; tokens: number; bytes: number; folder_exists: boolean; resumable: boolean; outcome: Outcome; prs: Pr[]; note: Note; trace: TraceFacts | null;
}
export interface Series { tokens: number[]; cost: number[]; sessions: number[]; active: number[]; tool_calls: number[]; errors: number[] }
export interface Stats {
  period: number; hourly: boolean; tokens: number; input: number; output: number; cache_read: number; cache_write: number; cost: number;
  sessions: number; active_seconds: number; tool_calls: number; tool_errors: number; edits: number; loops: number; avg_cost: number; fail_rate: number; merged_prs: number; cost_per_merged: number; series: Series;
}
export interface ChartDay { day: string; counts: number[] }
export interface History {
  total: number; shown: number; bytes: number; has_more: boolean; agents: string[]; chart: ChartDay[]; rows: SessionRow[]; stats: Stats; tags: string[];
}
export interface HistoryArgs { agent: string; query: string; mark: string; folder_deleted: boolean; day: number | null; period: number; limit: number; project?: string; session?: string }

export interface Span { id: number; turn: number; name: string; title: string; input: string; output: string; at: string; ms: number; offset: number; failed: boolean; denied: boolean;
  kind: "shell" | "read" | "search" | "edit" | "web" | "agent" | "mcp" | "plan" | "ask" | "other"; target: string; key: string; say: string; added: number; removed: number }
export interface Turn {
  id: number; at: string; prompt: string; reply: string; seconds: number; offset: number; cost: number; replies: number;
  out_tokens: number; in_tokens: number; peak_context: number; rss_peak: number | null; spans: Span[];
}
export interface FileEdit { path: string; edits: number; added: number; removed: number }
export interface ModelCost { model: string; input: number; output: number; cache_read: number; cache_write: number; cost: number }
export interface Request {
  turn: number; from: string; at: string; model: string; input: number; output: number; cache_read: number; cache_write: number;
  cost: number; cost_input: number; cost_output: number; cost_read: number; cost_write: number; saved: number; tools: number; helper: number | null;
}
export interface HelperStep { at: string; ms: number; kind: Span["kind"]; name: string; title: string; target: string; failed: boolean; denied: boolean }
export interface Helper {
  turn: number; span: number | null; label: string; role: string; model: string; from: string; to: string;
  requests: number; input: number; output: number; cache_read: number; cache_write: number; cost: number; steps: HelperStep[];
}
export interface DetailBody { requests: Request[]; compactions: string[]; helpers: Helper[]; turns: Turn[]; files: FileEdit[]; models: ModelCost[]; seconds: number; cost: number; tool_calls: number; failed: number; model_calls: number }
export interface Detail {
  file: string; agent: string; readable: boolean; title: string; project: string; cwd: string; branch: string; first: string | null; last: string | null;
  folder_exists: boolean; cost: number; usual_cost: number; tokens: number; outcome: Outcome; made: Made;
  facts: { last_text: string; wait_seconds: number; peak_context: number; compactions: number; loops: { what: string; detail: string; count: number }[]; context: number[]; model_switches: number; cache_hit_rate: number | null };
  detail: DetailBody; note: Note;
}

export interface PromptRow {
  id: string; file: string; index: number; text: string; project: string; session: string; at: string; words: number; turns: number; seconds: number; wait_before: number;
  out_tokens: number; in_tokens: number; peak_context: number; cost: number;
}
export interface Pattern { file_turns: number; plain_turns: number; file_n: number; plain_n: number; median_words: number; short_turns: number; long_turns: number; short_n: number; long_n: number }
export interface Prompts { total: number; shown: number; days: number; pattern: Pattern; total_cost: number; has_more: boolean; rows: PromptRow[] }

export interface LogLine { id: string; file: string; at: string; level: "info" | "warn" | "error"; project: string; session: string; message: string; tool: string; what: string; why: string }
export interface LogGroup { key: string; level: LogLine["level"]; title: string; why: string; count: number; sessions: number; projects: string[]; first: string; last: string; recent: LogLine[] }
export interface Logs { total: number; shown: number; days: number; errors: number; slots: [number, number][]; projects: string[]; found: number; groups: LogGroup[] }

export type AgentState = "working" | "needs_input" | "idle" | "unknown";
export interface GitState { branch: string; dirty: number; ahead: number; has_upstream: boolean; summary: string; tone: string }
export interface LiveAgent {
  pid: number; ppid: number; kind: string; is_mcp: boolean; elapsed: number; cpu: number; rss: number; cwd: string | null; project: string; command: string;
  busy_children: boolean; state: AgentState; title: string | null; cost: number | null; session_file: string | null; last_event: string | null; orphaned: boolean;
  git: GitState | null; memory: [number, number][]; name: string; activity: Activity | null;
}
export type StepKind = Span["kind"] | "reply" | "think" | "prompt";
export interface LiveStep { kind: StepKind; title: string; target: string; failed: boolean }
/** What a running agent is doing, from the end of its log. `ask` is the question it put to you. */
export interface Activity {
  doing: string; kind: StepKind; target: string; ask: string | null; prompt: string | null; reply: string | null;
  helpers: number; tools: number; errors: number; recent: LiveStep[];
}
export interface TimelineSession {
  file: string; title: string; agent: string; project: string; first: number; last: number; spans: [number, number][];
  cost: number; outcome: string; tone: string; errors: number;
}
export interface Timeline { from: number; to: number; total: number; sessions: TimelineSession[] }
export interface Live {
  agents: LiveAgent[]; mcp: LiveAgent[]; groups: { name: string; processes: number; rss: number; cpu: number; dev: boolean }[];
  machine: { memory_total: number; memory_used: number; swap_used: number }; working: number; needs_input: number; at: string;
}
export interface ShareScan { empty: boolean; found: { id: string; label: string; tone: string; count: number; sample: string }[] }
