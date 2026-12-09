// Mirrors afterward-core::today. Keep the two in step.
export interface SessionInfo { id: string; file: string; agent: string; project: string; title: string; last: string; tokens_in: number; tokens_out: number; cache_read: number }
export interface Snapshot { memory_total: number; memory_used: number; disk_total: number; disk_free: number; agents_running: number; agents_rss: number }
export interface Attention { id: string; tone: "amber" | "red" | "blue"; title: string; subtitle: string; why: string; action: string; goto: string }
export interface Rule { id: string; name: string; detail: string; enabled: boolean; next: string | null }
export interface Summary {
  recent: SessionInfo[]; sessions: number; today_sessions: number; tokens_in: number; tokens_out: number; cache_read: number; tokens_series: number[];
  system: Snapshot; attention: Attention[]; rules: Rule[]; has_logs: boolean;
}
