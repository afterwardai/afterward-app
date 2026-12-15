// Realistic sample data so `pnpm dev` in a plain browser shows every screen.
import type * as T from "./types";
const GB = 1e9;
const day = (n: number) => new Date(Date.now() - n * 86_400_000).toISOString();

export const sampleStorage = (): T.StorageNow => {
  const now = Math.floor(Date.now() / 1000);
  const samples = Array.from({ length: 96 }, (_, i) => ({ t: now - (95 - i) * 900, free: (300 - Math.sin(i / 11) * 12 - i * 0.12) * GB, used: 0 }));
  return { disk: { name: "Macintosh HD", total: 994 * GB, free: 288 * GB, used: 706 * GB }, samples, floor_bytes: 50 * GB, alerts: [], safe_bytes: 133 * GB };
};
export const sampleCategories = (): T.Category[] => [
  { id: "developer", name: "Developer", bytes: 267 * GB, folders: ["~/Developer", "~/.cargo"], goto: "cleanup/clean" },
  { id: "apps", name: "Apps", bytes: 29.5 * GB, folders: ["/Applications"], goto: "cleanup/apps" },
  { id: "agent", name: "Agent data", bytes: 10.4 * GB, folders: ["~/.claude", "~/.codex"], goto: "cleanup/clean" },
  { id: "documents", name: "Documents", bytes: 1.7 * GB, folders: ["~/Documents", "~/Downloads"], goto: "cleanup/files" },
  { id: "media", name: "Media", bytes: 0.4 * GB, folders: ["~/Movies", "~/Pictures"], goto: "cleanup/files" },
];
const leaf = (name: string, gb: number, extra: Partial<T.MapNode> = {}): T.MapNode => ({ name, path: `~/${name}`, bytes: gb * GB, hint: null, cleanable: false, children: [], ...extra });
export const sampleMap = (): T.MapResult => ({
  groups: [{ id: "developer", name: "Developer", detail: "Your code and build output", bytes: 267 * GB }, { id: "library", name: "Library", detail: "App data, caches and containers", bytes: 61 * GB }, { id: "tools", name: "Tool folders", detail: ".cache, .codex, .rustup...", bytes: 22 * GB }, { id: "files", name: "Your files", detail: "Documents, Downloads, Movies...", bytes: 4 * GB }, { id: "apps", name: "Applications", detail: "Installed apps", bytes: 29.5 * GB }],
  hotspots: [
    { path: "~/Developer/inferx/target", name: "target", parent: "~/Developer/inferx", bytes: 48.5 * GB, hint: "Build output (Rust or Java). Safe to delete; the next build recreates it.", cleanable: true },
    { path: "~/Developer/ax-worktrees/gateway/target", name: "target", parent: "~/Developer/ax-worktrees/gateway", bytes: 28.4 * GB, hint: "Build output (Rust or Java). Safe to delete; the next build recreates it.", cleanable: true },
    { path: "~/Library/Developer/Xcode/DerivedData", name: "DerivedData", parent: "~/Library/Developer/Xcode", bytes: 14.8 * GB, hint: "Xcode build products. Rebuilt on demand.", cleanable: true },
    { path: "~/.lmstudio", name: ".lmstudio", parent: "~", bytes: 9.6 * GB, hint: "Language models downloaded by LM Studio.", cleanable: false },
  ],
  tree: { name: "~", path: "~", bytes: 360 * GB, hint: null, cleanable: false, children: [
    { ...leaf("Developer", 267), children: [leaf("inferx", 96, { children: [leaf("target", 48.5, { cleanable: true, hint: "Build output" }), leaf("crates", 4), leaf("Smaller items", 3)] }), leaf("ax-worktrees", 71), leaf("afterward", 38), leaf("compute-hub", 22), leaf("Smaller items", 40)] },
    { ...leaf("Library", 61), children: [leaf("Developer", 17, { cleanable: true }), leaf("Application Support", 24), leaf("Caches", 11, { cleanable: true }), leaf("Containers", 9)] },
    leaf(".cache", 14, { cleanable: true, hint: "Tool and model caches. Rebuilt on demand." }), leaf(".claude", 8), leaf(".lmstudio", 9.6), leaf("Documents", 1.7), leaf("Smaller items", 4),
  ] },
  home_total: 360 * GB, apps: 29.5 * GB,
});

const ent = (id: string, kind: string, name: string, gb: number, extra: Partial<T.Entry> = {}): T.Entry => ({ id, kind, name, path: `~/Developer/${name}`, repo: null, branch: null, note: "", bytes: gb * GB, artifact_bytes: gb * GB, artifacts: [], last_activity: day(20), proofs: [], agent_running: false, ...extra });
export const sampleScan = (): T.Scan => ({
  scanned_at: new Date().toISOString(), roots: ["~/Developer"], warnings: [], safe_bytes: 181.6 * GB, total_bytes: 197.4 * GB,
  items: [
    { id: "build_folders", tier: "rebuildable", title: "Build folders · 13 projects", subtitle: "target, node_modules, .next, dist in your workspaces", regret: "Rebuilds in a few minutes", bytes: 132.7 * GB, last_used: day(2), preselected: true, entries: [
      ent("repo:inferx", "repo", "inferx", 48.5, { artifacts: [{ path: "~/Developer/inferx/target", bytes: 48.5 * GB }], last_activity: day(1) }),
      ent("ws:gateway", "workspace", "10k-rps-api-gateway", 29, { artifacts: [{ path: "~/Developer/ax-worktrees/10k-rps-api-gateway/target", bytes: 28.4 * GB }, { path: "~/Developer/ax-worktrees/10k-rps-api-gateway/py/.venv", bytes: 0.6 * GB }], last_activity: day(9) }),
      ent("ws:noyce", "workspace", "reverent-noyce", 21.7, { artifacts: [{ path: "~/Developer/worktrees/reverent-noyce/target", bytes: 21 * GB }], last_activity: day(30) })] },
    { id: "caches", tier: "rebuildable", title: "Tool caches · 7", subtitle: "npm cache, Claude edit-rewind history, Homebrew downloads", regret: "Downloads again when needed", bytes: 0.7 * GB, last_used: null, preselected: true, entries: [ent("ca:npm", "cache", "npm cache", 0.2, { note: "Re-downloaded when needed" }), ent("ca:brew", "cache", "Homebrew downloads", 0.5, { note: "Old bottles and downloads" })] },
    { id: "merged", tier: "on_remote", title: "7 workspaces, pull request merged or closed", subtitle: "api-endpoint-subroutes, misty-squid and 5 more", regret: "Recreate it from GitHub in a minute", bytes: 32.9 * GB, last_used: day(1), preselected: true, entries: [
      ent("ws:api", "workspace", "api-endpoint-subroutes", 3.3, { proofs: [{ ok: true, text: "PR #4479 merged" }, { ok: true, text: "Working tree is clean" }, { ok: true, text: "Every commit is on a remote" }, { ok: true, text: "No agent is running here" }] }),
      ent("ws:misty", "workspace", "misty-squid", 0.2, { proofs: [{ ok: true, text: "PR #7 merged" }, { ok: true, text: "Working tree is clean" }] })] },
    { id: "uncommitted", tier: "only_here", title: "79 workspaces with uncommitted changes", subtitle: "scratch-liquid, spike-queue", regret: "Lost, unless we save a snapshot first", bytes: 13.2 * GB, last_used: day(40), preselected: false, entries: [
      ent("ws:scratch", "workspace", "scratch-liquid", 2.4, { artifact_bytes: 1.9 * GB, artifacts: [{ path: "node_modules", bytes: 1.9 * GB }], proofs: [{ ok: false, text: "14 uncommitted changes" }, { ok: true, text: "Not opened for 40 days" }] })] },
    { id: "leftovers", tier: "only_here", title: "Leftover chat history · 383", subtitle: "Left behind by agents in projects that no longer exist", regret: "Lost for good", bytes: 3.5 * GB, last_used: null, preselected: false, entries: [ent("ss:a", "session", "scratch/old-demo", 0.02, { note: "Chat history for a folder that no longer exists" })] },
  ],
});
export const samplePlan = (ids: string[], confirm: boolean, forGood: T.Tier[] = []): T.Outcome => {
  const sc = sampleScan(); const rows: T.Row[] = [];
  for (const it of sc.items) for (const e of it.entries) if (ids.includes(e.id)) rows.push({ id: e.id, name: e.name, path: e.path, action: it.id === "build_folders" ? "purge" : e.kind === "cache" ? "clear" : "remove", item: it.id, tier: it.tier, bytes: it.id === "build_folders" ? e.artifact_bytes : e.bytes, paths: it.id === "build_folders" ? e.artifacts.map((a) => a.path) : [e.path], snapshot: it.tier === "only_here" && e.kind === "workspace", permanent: forGood.includes(it.tier), refused: null, gone: false });
  const bytes = rows.reduce((a, r) => a + r.bytes, 0);
  return { dry_run: !confirm, plan: { rows, bytes, count: rows.length, snapshots: rows.filter((r) => r.snapshot).length, refused: 0 }, freed: confirm ? bytes : 0, removed: confirm ? rows.length : 0, failures: [], snapshots: [], restores: confirm ? rows.filter((r) => !r.permanent && r.action === "remove").map((r) => ({ row: r.id, id: "r-" + r.id })) : [] };
};
export const sampleSources = (): T.Sources => ({
  sources: [
    { id: "claude", name: "Claude Code transcripts", detail: "Every session you ran, in ~/.claude/projects", tier: "only_here", archivable: true, paths: ["~/.claude/projects"], bytes: 6.2 * GB, keep_days: 60 },
    { id: "codex", name: "Codex sessions", detail: "~/.codex/sessions", tier: "only_here", archivable: true, paths: ["~/.codex/sessions"], bytes: 1.4 * GB, keep_days: 60 },
    { id: "xcode", name: "Xcode", detail: "DerivedData and device support", tier: "rebuildable", archivable: false, paths: ["~/Library/Developer/Xcode/DerivedData"], bytes: 14.8 * GB, keep_days: null },
    { id: "pkg", name: "Package caches", detail: "npm, pnpm, cargo registry, pip", tier: "rebuildable", archivable: false, paths: ["~/.npm/_cacache"], bytes: 7.9 * GB, keep_days: null },
    { id: "brew", name: "Homebrew downloads", detail: "Installers Homebrew already used", tier: "rebuildable", archivable: false, paths: ["~/Library/Caches/Homebrew"], bytes: 0.9 * GB, keep_days: null },
  ],
  docker: { state: "", total: 24.6 * GB, reclaimable: 13.1 * GB, build_cache: 5.8 * GB },
  clearable: [{ source: "xcode", id: "src:xcode:~/Library/Developer/Xcode/DerivedData", path: "~/Library/Developer/Xcode/DerivedData" }, { source: "pkg", id: "src:pkg:~/.npm/_cacache", path: "~/.npm/_cacache" }, { source: "brew", id: "src:brew:~/Library/Caches/Homebrew", path: "~/Library/Caches/Homebrew" }],
});
export const sampleHistory = (): T.History => {
  const today = new Date(); const weeks: (string | null)[][] = [];
  const mon = new Date(today); mon.setDate(today.getDate() - ((today.getDay() + 6) % 7));
  for (let w = 25; w >= 0; w--) { const col: (string | null)[] = []; for (let d = 0; d < 7; d++) { const x = new Date(mon); x.setDate(mon.getDate() - w * 7 + d); col.push(x > today ? null : x.toISOString().slice(0, 10)); } weeks.push(col); }
  const days = weeks.flat().filter((d): d is string => !!d && (d.charCodeAt(9) + d.charCodeAt(8)) % 4 === 0).map((d, i) => ({ day: d, bytes: (1 + (i % 7)) * 1.3 * GB, runs: 1 + (i % 3) }));
  return { summary: { total_bytes: days.reduce((a, d) => a + d.bytes, 0), runs: days.length + 6, active_days: days.length, current_streak: 2, longest_streak: 5, first: day(180), best: days[3] ?? null, days },
    weeks, recent: [{ date: day(0.2), bytes: 9.6 * GB, items: 3, kind: "build folders" }, { date: day(3), bytes: 4.2 * GB, items: 6, kind: "workspaces" }],
    restores: [{ id: "r1", date: day(1), name: "misty-squid", bytes: 0.2 * GB, path: "~/Developer/worktrees/misty-squid", trash: "~/.Trash/misty-squid", repo: "~/Developer/api", branch: "misty-squid", restored: false, can_restore: true }],
    archives: [{ name: "claude-2026-11-03-091200.tgz", path: "x", bytes: 0.4 * GB, date: day(30) }] };
};
export const sampleVault = (): T.VaultItem[] => [{ id: "20261201-101500-scratch-liquid", name: "scratch-liquid", path: "~/Developer/worktrees/scratch-liquid", repo_path: "~/Developer/liquid", branch: "scratch", head_sha: "a1b2c3d4", date: day(5), has_bundle: true, has_patch: true, has_untracked: false, bytes: 0.03 * GB, notes: [] }];
export const sampleStartup = (): T.StartupItem[] => [
  { id: "a", label: "com.docker.helper", name: "Docker", path: "~/Library/LaunchAgents/com.docker.helper.plist", scope: "Launch agent", enabled: true, can_toggle: true, app_path: "/Applications/Docker.app", memory: 0.82 * GB },
  { id: "b", label: "com.spotify.webhelper", name: "Spotify", path: "~/Library/LaunchAgents/com.spotify.webhelper.plist", scope: "Launch agent", enabled: false, can_toggle: true, app_path: null, memory: null },
  { id: "c", label: "com.google.keystone.agent", name: "Google", path: "/Library/LaunchAgents/com.google.keystone.agent.plist", scope: "Launch agent (all users)", enabled: true, can_toggle: false, app_path: null, memory: 0.04 * GB },
];
export const sampleTasks = (): T.Task[] => [
  { id: "dns", title: "Flush the DNS cache", detail: "Fixes sites that will not load after a network change.", needs_password: true, command: "dscacheutil -flushcache; killall -HUP mDNSResponder", last_run: null },
  { id: "launch_services", title: "Rebuild Launch Services", detail: "Fixes duplicate entries in the Open With menu.", needs_password: false, command: "lsregister -kill -r", last_run: day(40) },
  { id: "verify_disk", title: "Verify the startup disk", detail: "Checks the file system for errors without changing anything.", needs_password: false, command: "diskutil verifyVolume /", last_run: null },
  { id: "spotlight", title: "Reindex Spotlight", detail: "Rebuilds search for the startup disk. Takes a while and slows the Mac meanwhile.", needs_password: true, command: "mdutil -E /", last_run: null },
];
export const sampleRules = (): T.Rules => ({ allow_unattended: false, rules: [
  { id: "build", name: "Clear old build folders", title: "Clear build folders nobody opened for 14 days", detail: "Runs when free space is below 60 GB", tier: "rebuildable", archived_not_deleted: false, enabled: false, days: 14, gb: 60, last_run: null, last_freed: 0, next: null, interval_hours: 20 },
  { id: "merged", name: "Clean merged workspaces", title: "Remove a workspace 3 days after its pull request merges", detail: "Asks first when a workspace holds more than 5 GB", tier: "on_remote", archived_not_deleted: false, enabled: true, days: 3, gb: 5, last_run: day(2), last_freed: 3.3 * GB, next: day(-0.1), interval_hours: 20 },
  { id: "docker", name: "Prune Docker build cache", title: "Prune Docker build cache above 20 GB", detail: "Checks once a day", tier: "rebuildable", archived_not_deleted: false, enabled: false, days: 0, gb: 20, last_run: null, last_freed: 0, next: null, interval_hours: 20 },
  { id: "transcripts", name: "Archive old transcripts", title: "Archive transcripts older than 60 days", detail: "Once a month, packed into a file you can restore", tier: "only_here", archived_not_deleted: true, enabled: false, days: 60, gb: 0, last_run: null, last_freed: 0, next: null, interval_hours: 672 },
] });
export const sampleRuns = (): T.RuleRun[] => [
  { time: day(2), rule: "merged", name: "Clean merged workspaces", mode: "manual", bytes: 3.3 * GB, count: 2, notes: ["Moved 3.30 GB to the Trash (2 items)."] },
  { time: day(4), rule: "build", name: "Clear old build folders", mode: "dry_run", bytes: 21 * GB, count: 3, notes: ["Would clear 21.0 GB.", "Waiting for you: unattended cleaning is off in settings."] },
];
export const sampleRulePreview = (id: string): T.RuleRun => ({ time: new Date().toISOString(), rule: id, name: id, mode: "dry_run", bytes: id === "build" ? 21 * GB : id === "merged" ? 3.3 * GB : id === "docker" ? 5.8 * GB : 0.4 * GB, count: 2, notes: [] });
export const sampleSettings = (): T.Settings => ({ settings: { floor_gb: 50, rate_gb: 10, stale_days: 14, vault_days: 30, roots: [], allow_unattended: false, keep_days_claude: 60, keep_days_codex: 60 }, keep: [] });

// ---- Trash ---------------------------------------------------------------------------------------------------------------
export const sampleTrash = (): T.TrashScan => {
  const day = (n: number) => new Date(Date.now() - n * 86_400_000).toISOString();
  const items: T.TrashItem[] = [
    { name: "old-api-server", bytes: 6.4e9, dir: true, changed: day(52), age_days: 52 },
    { name: "Screen Recording 2026-10-02.mov", bytes: 2.1e9, dir: false, changed: day(61), age_days: 61 },
    { name: "node_modules", bytes: 1.3e9, dir: true, changed: day(3), age_days: 3 },
    { name: "llama-3-8b.Q4.gguf", bytes: 0.9e9, dir: false, changed: day(34), age_days: 34 },
    { name: "export (3).zip", bytes: 120e6, dir: false, changed: day(1), age_days: 1 },
    { name: "notes.txt", bytes: 4e3, dir: false, changed: day(9), age_days: 9 },
  ];
  const old = items.filter((i) => (i.age_days ?? 0) >= 30);
  return { readable: true, why: null, count: items.length, bytes: items.reduce((a, i) => a + i.bytes, 0), items, old_bytes: old.reduce((a, i) => a + i.bytes, 0), old_count: old.length };
};
export const samplePlanTrash = (s: T.TrashScan, args: { older_than_days?: number; all?: boolean; names?: string[] }) => {
  const list = s.items.filter((i) => args.all || (args.older_than_days !== undefined && (i.age_days ?? 0) >= args.older_than_days) || args.names?.includes(i.name));
  return { dry_run: true, plan: { count: list.length, bytes: list.reduce((a, i) => a + i.bytes, 0), items: list } };
};
export const sampleEmptied = (p?: { count: number; bytes: number }): T.TrashEmptied => ({ count: p?.count ?? 0, bytes: p?.bytes ?? 0, failed: [] });
