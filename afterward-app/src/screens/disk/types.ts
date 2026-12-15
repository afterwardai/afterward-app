// Mirrors crates/afterward-core/src/disk. Keep the two in step.
export type Tier = "rebuildable" | "on_remote" | "only_here";
export const TIERS: { id: Tier; title: string; meaning: string }[] = [
  { id: "rebuildable", title: "Rebuildable", meaning: "your next build recreates it" },
  { id: "on_remote", title: "On a remote", meaning: "it is all on GitHub" },
  { id: "only_here", title: "Only here", meaning: "nowhere else has it" },
];
export const tierTitle = (t: Tier) => TIERS.find((x) => x.id === t)!.title;

export interface DiskInfo { name: string; total: number; free: number; used: number }
export interface Sample { t: number; free: number; used: number }
export interface Alert { kind: string; title: string; message: string }
export interface StorageNow { disk: DiskInfo; samples: Sample[]; floor_bytes: number; alerts: Alert[]; safe_bytes: number }
export interface Category { id: string; name: string; bytes: number; folders: string[]; goto: string | null }
export interface Hotspot { path: string; name: string; parent: string; bytes: number; hint: string | null; cleanable: boolean }
export interface MapNode { name: string; path: string; bytes: number; hint: string | null; cleanable: boolean; children: MapNode[] }
export interface MapResult { groups: { id: string; name: string; detail: string; bytes: number }[]; hotspots: Hotspot[]; tree: MapNode; home_total: number; apps: number }

export interface Artifact { path: string; bytes: number }
export interface Proof { ok: boolean; text: string }
export interface Entry {
  id: string; kind: string; name: string; path: string; repo: string | null; branch: string | null; note: string; bytes: number; artifact_bytes: number;
  artifacts: Artifact[]; last_activity: string | null; proofs: Proof[]; agent_running: boolean;
}
export interface Item { id: string; tier: Tier; title: string; subtitle: string; regret: string; bytes: number; last_used: string | null; entries: Entry[]; preselected: boolean }
export interface Scan { items: Item[]; safe_bytes: number; total_bytes: number; scanned_at: string; roots: string[]; warnings: string[] }

export interface Row { id: string; name: string; path: string; action: "purge" | "remove" | "clear"; item: string; tier: Tier; bytes: number; paths: string[]; snapshot: boolean; permanent: boolean; refused: string | null; gone: boolean }
export interface Plan { rows: Row[]; bytes: number; count: number; snapshots: number; refused: number }
export interface Outcome { dry_run: boolean; plan: Plan; freed: number; removed: number; failures: { id: string; name: string; why: string }[]; snapshots: string[]; restores: { row: string; id: string }[] }

export interface Source { id: string; name: string; detail: string; tier: Tier; archivable: boolean; paths: string[]; bytes: number; keep_days: number | null }
export interface Docker { state: string; total: number | null; reclaimable: number | null; build_cache: number | null }
export interface Sources { sources: Source[]; docker: Docker; clearable: { source: string; id: string; path: string }[] }

export interface Day { day: string; bytes: number; runs: number }
export interface HistorySummary { total_bytes: number; runs: number; active_days: number; current_streak: number; longest_streak: number; first: string | null; best: Day | null; days: Day[] }
export interface Restore { id: string; date: string; name: string; bytes: number; path: string; trash: string | null; repo: string | null; branch: string | null; restored: boolean; can_restore: boolean }
export interface Archived { name: string; path: string; bytes: number; date: string }
export interface History { summary: HistorySummary; weeks: (string | null)[][]; recent: { date: string; bytes: number; items: number; kind: string }[]; restores: Restore[]; archives: Archived[] }
export interface VaultItem { id: string; name: string; path: string; repo_path: string; branch: string | null; head_sha: string; date: string; has_bundle: boolean; has_patch: boolean; has_untracked: boolean; bytes: number; notes: string[] }

export interface StartupItem { id: string; label: string; name: string; path: string; scope: string; enabled: boolean; can_toggle: boolean; app_path: string | null; memory: number | null }
export interface Task { id: string; title: string; detail: string; needs_password: boolean; command: string; last_run: string | null }

export interface Rule { id: string; name: string; title: string; detail: string; tier: Tier; archived_not_deleted: boolean; enabled: boolean; days: number; gb: number; last_run: string | null; last_freed: number; next: string | null; interval_hours: number }
export interface RuleRun { time: string; rule: string; name: string; mode: "dry_run" | "manual" | "auto"; bytes: number; count: number; notes: string[] }
export interface Rules { rules: Rule[]; allow_unattended: boolean }
export interface Settings { settings: { floor_gb: number; rate_gb: number; stale_days: number; vault_days: number; roots: string[]; allow_unattended: boolean; keep_days_claude: number; keep_days_codex: number }; keep: string[] }

export interface TrashItem { name: string; bytes: number; dir: boolean; changed: string | null; age_days: number | null }
export interface TrashScan { readable: boolean; why: string | null; count: number; bytes: number; items: TrashItem[]; old_bytes: number; old_count: number }
export interface TrashEmptied { count: number; bytes: number; failed: string[] }
