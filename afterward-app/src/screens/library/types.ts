// Shapes returned by crates/afterward-core/src/library. Keep in step with the Rust structs.
export type Tier = "rebuildable" | "onRemote" | "onlyHere";

export interface Planned { name: string; path: string; kind: string; bytes: number; command?: string }
export interface Skip { path: string; reason: string }
export interface Outcome { confirm: boolean; items: Planned[]; bytes: number; moved: string[]; freed: number; failed: Skip[]; skipped: Skip[] }

export interface Leftover { kind: string; path: string; bytes: number; holds_data: boolean; tier: Tier }
export interface App {
  name: string; path: string; bundle_id: string; version: string; source: "App Store" | "Homebrew" | "Download"; cask: string;
  bytes: number; last_opened: string | null; days_unused: number | null; leftovers: Leftover[]; leftover_bytes: number; total_bytes: number;
  removable: boolean; developer_tool: boolean; running: boolean; icon?: string | null;
}
export interface Orphan { bundle_id: string; leftovers: Leftover[]; bytes: number; holds_data: boolean }
export interface AppsScan { supported: boolean; apps: App[]; orphans: Orphan[]; orphan_bytes: number }

export interface BigFile {
  path: string; name: string; folder: string; bytes: number; opened: string | null; days_unused: number | null; in_cloud: boolean;
  kind: "Movies" | "Virtual machines" | "Archives" | "Disk images" | "Other"; tier: Tier; regret: string; package: boolean;
}
export interface LargeScan { files: BigFile[]; count: number; total_bytes: number; min_bytes: number; root: string }

export interface DupFile { path: string; name: string; folder: string; modified: string | null }
export interface DupGroup { size: number; hash: string; files: DupFile[]; keep: number; reclaim: number }
export interface DupScan { groups: DupGroup[]; group_count: number; scanned_files: number; reclaim: number; duplicate_files: number; roots: string[] }

export interface FolderEntry { name: string; path: string; bytes: number; is_dir: boolean; modified: string | null; share: number }
export interface FolderScan { path: string; parent: string | null; shown: string; total_bytes: number; entries: FolderEntry[] }

export interface DockerUsage { kind: string; total: string; active: string; size: string; reclaimable: string }
export interface DockerItem { key: string; kind: "images" | "containers" | "volumes" | "builder"; name: string; detail: string; bytes: number; dangerous: boolean; tier: Tier; command: string }
export interface CacheRecord { id: string; description: string; kind: string; bytes: number; in_use: boolean; age: string }
export interface DockerReport {
  installed: boolean; running: boolean; binary: string | null; runtime: string | null; error: string | null;
  usage: DockerUsage[]; items: DockerItem[]; cache: CacheRecord[]; reclaimable_bytes: number;
}

export interface Model {
  id: string; path: string; shown_path: string; name: string; source: string; source_label: string; bytes: number; local_bytes: number; format: string;
  modified: string | null; last_used: string | null; days_unused: number | null; ollama_tag: string | null; linked_to: string | null; is_dir: boolean;
  big: boolean; can_move: boolean; tier: Tier; duplicate: boolean; dup_group: number | null; duplicate_of: string[]; advice: string | null;
}
export interface Drive { name: string; path: string; free: number; total: number; removable: boolean }
export interface ModelsScan {
  items: Model[]; sources: { id: string; label: string; count: number; bytes: number }[]; total_bytes: number; duplicate_reclaim: number;
  drives: Drive[]; ollama: { installed: boolean; binary: string | null }; missing_folders: string[];
}
export interface MovePlan { confirm: boolean; ok: boolean; from: string; to: string; bytes: number; dest_free: number | null; problems: string[]; done: boolean; error: string | null; original_in_trash: boolean }
