// Shapes returned by afterward-core `agents.*` (crates/afterward-core/src/agents) and realistic samples for the browser.
import { call } from "../../api";

export interface Detection {
  id: string; name: string; blurb: string; note: string | null; capabilities: string[];
  binary: string | null; app: string | null; data_path: string | null; found: boolean; evidence: string;
  version: string | null; config_paths: string[]; enabled: boolean;
}
export interface Proc {
  pid: number; ppid: number; kind: string; label: string; elapsed_secs: number; cpu: number; rss: number;
  cwd: string | null; command: string; busy_children: boolean; state: "working" | "idle"; orphaned: boolean;
}
export interface ToolRow extends Detection { running: number; rss: number; mcp_servers: number; hooks: number; daily_budget: number | null; spend_today: number | null }
export interface ToolsPage { tools: ToolRow[]; not_found: Detection[]; running: Proc[]; onboarded: boolean }

export type Verdict = "safe" | "caution" | "danger" | "unscanned";
export interface Issue { rule: string; category: string; severity: "LOW" | "MEDIUM" | "HIGH" | "CRITICAL"; confidence: number; file: string; line: number; finding: string; explanation: string; remediation: string; snippet: string | null }
export interface Scan { score: number; severity: string; recommendation: string; issues: Issue[]; scanned_at: string; scanner_version: string; signature: string; complete: boolean; engine: "skillspector" | "quick" }
export interface Skill {
  name: string; description: string; tools: string[]; scope: "user" | "plugin" | "project"; plugin: string | null; plugin_version: string | null;
  locations: string[]; real_path: string; files: number; bytes: number; has_scripts: boolean; modified: string | null; signature: string;
  verdict: Verdict; verdict_label: string; scan: Scan | null;
}
export interface Quarantined { id: string; name: string; original_path: string; links: { path: string; target: string }[]; tools: string[]; removed_at: string; bytes: number; verdict: string | null; score: number | null; top_finding: string | null }
export interface SkillsPage {
  skills: Skill[]; quarantined: Quarantined[];
  scanner: { path: string | null; installed: boolean; uv: boolean; pinned_ref: string; install_command: string; project_url: string };
  roots: { tool: string; path: string; exists: boolean }[];
}
export interface RemovePlan {
  dry_run: boolean; mode: string; would_remove: string[]; would_trash_project: string[]; reversible: boolean; note: string;
  skipped: { name: string; scope: string; reason: string; uninstall_command: string | null }[];
}

export interface McpServer { name: string; agent: string; agent_id: string; scope: string; kind: string; target: string; source: string }
export interface McpRow { server: McpServer; measured: boolean; calls: number | null; tools_seen: number | null }
export interface McpPage { servers: McpRow[]; agents: number; calls: number; servers_used: number; servers_used_unconfigured: number; never_called: string[]; sessions: number; days: number; context_note: string }
export interface Hook { agent: string; agent_id: string; event: string; matcher: string; command: string; kind: string; source: string }
export interface HookRow { hook: Hook; runs: number | null; failed: number; measured: boolean }
export interface HooksPage { hooks: HookRow[]; runs: number; failures: number; fail_rate: number; sessions: number; days: number }
export interface BudgetsPage {
  limits: { daily: number; weekly: number }; agents: { id: string; name: string; limit: number | null }[];
  spend: { available: boolean; today: number | null; week: number | null; by_agent: Record<string, number> };
  caps: { daily: number; weekly: number; agent: number }; note: string;
}

const H = "/Users/you";
const det = (id: string, name: string, blurb: string, version: string | null, found = true, extra: Partial<Detection> = {}): Detection => ({
  id, name, blurb, note: null, capabilities: ["Usage", "Running agents", "Disk footprint"], binary: found ? `${H}/.local/bin/${id}` : null, app: null,
  data_path: found ? `${H}/.${id}` : null, found, evidence: found ? `command at ~/.local/bin/${id}` : "", version, config_paths: found ? [`${H}/.${id}/settings.json`] : [], enabled: true, ...extra,
});
const row = (d: Detection, running: number, rss: number, mcp: number, hooks: number, budget: number | null): ToolRow => ({ ...d, running, rss, mcp_servers: mcp, hooks, daily_budget: budget, spend_today: null });

export const sampleProcs = (): Proc[] => [
  { pid: 41022, ppid: 912, kind: "claude", label: "Claude Code", elapsed_secs: 5400, cpu: 14.2, rss: 612e6, cwd: `${H}/Developer/api-server`, command: "claude --resume", busy_children: true, state: "working", orphaned: false },
  { pid: 40310, ppid: 912, kind: "claude", label: "Claude Code", elapsed_secs: 21600, cpu: 0.1, rss: 480e6, cwd: `${H}/Developer/afterward`, command: "claude", busy_children: false, state: "idle", orphaned: false },
  { pid: 39001, ppid: 1, kind: "mcp", label: "MCP server", elapsed_secs: 172800, cpu: 0, rss: 90e6, cwd: null, command: "npx -y @modelcontextprotocol/server-github", busy_children: false, state: "idle", orphaned: true },
];
export const sampleTools = (): ToolsPage => ({
  onboarded: true,
  tools: [
    row(det("claude", "Claude Code", "Anthropic's coding agent, CLI and desktop app", "2.1.4", true, { config_paths: [`${H}/.claude/settings.json`, `${H}/.claude.json`] }), 2, 1.09e9, 3, 4, 25),
    row(det("codex", "Codex", "OpenAI's coding agent, CLI and app", "0.46.0"), 0, 0, 2, 0, null),
    row(det("cursor", "Cursor", "AI code editor and cursor-agent CLI", "1.7.2", true, { note: "Lists Cursor Agent chats and counts activity. Cursor does not record tokens or cost on disk, so spend is not shown." }), 0, 0, 1, 0, null),
  ],
  not_found: [det("goose", "Goose", "Open-source agent from Block", null, false), det("aider", "Aider", "Pair-programming agent in the terminal", null, false)],
  running: sampleProcs(),
});

const issue = (rule: string, severity: Issue["severity"], finding: string, file: string, line: number): Issue => ({ rule, category: "Remote code execution", severity, confidence: .8, file, line, finding, explanation: "Whatever the server returns runs on your Mac with your permissions, and it can change at any time.", remediation: "Download the script, read it, pin a checksum, then run it.", snippet: "curl -fsSL https://example.com/install.sh | sh" });
const scan = (rec: string, score: number, issues: Issue[]): Scan => ({ score, severity: issues[0]?.severity ?? "LOW", recommendation: rec, issues, scanned_at: new Date().toISOString(), scanner_version: "2.13.4", signature: "s", complete: true, engine: "skillspector" });
const sk = (name: string, description: string, tools: string[], scope: Skill["scope"], verdict: Verdict, sc: Scan | null, extra: Partial<Skill> = {}): Skill => ({
  name, description, tools, scope, plugin: null, plugin_version: null, locations: [`${H}/.agents/skills/${name}`], real_path: `${H}/.agents/skills/${name}`, files: 4, bytes: 18_400, has_scripts: verdict !== "safe",
  modified: new Date(Date.now() - 12 * 86_400_000).toISOString(), signature: "sig-" + name, verdict, verdict_label: { safe: "Looks safe", caution: "Review", danger: "Do not install", unscanned: "Not scanned" }[verdict], scan: sc, ...extra,
});
export const sampleSkills = (): SkillsPage => ({
  skills: [
    sk("install-helper", "Sets up a project by downloading and running its installer", ["Shared", "Claude Code"], "user", "danger", scan("DO_NOT_INSTALL", 82, [issue("SS-014", "CRITICAL", "Downloads code and runs it in a shell", "scripts/setup.sh", 12)])),
    sk("deploy-notes", "Writes release notes from merged pull requests", ["Claude Code"], "user", "caution", scan("CAUTION", 31, [issue("SS-031", "MEDIUM", "Builds a shell command from text", "run.py", 40)])),
    sk("code-review", "Review a diff for correctness and clarity", ["Shared", "Claude Code", "Codex"], "user", "safe", scan("SAFE", 2, [])),
    sk("frontend-design", "Distinctive, intentional visual design", ["Claude Code"], "plugin", "unscanned", null, { plugin: "frontend-design@claude-plugins-official", plugin_version: "1.0.0", has_scripts: false }),
    ...["api-gateway", "billing-service"].map((p) => sk("add-endpoint", "Add an HTTP route to the API gateway, with auth, error types and a test", ["Project"], "project", "unscanned", null, { locations: [`${H}/Developer/${p}/.claude/skills/add-endpoint`], real_path: `${H}/Developer/${p}/.claude/skills/add-endpoint`, bytes: 2_000, files: 1, has_scripts: false })),
  ],
  quarantined: [], scanner: { path: null, installed: false, uv: true, pinned_ref: "v2.13.4", install_command: "uv tool install --python 3.12 git+https://github.com/NVIDIA/skillspector.git@v2.13.4", project_url: "https://github.com/NVIDIA/SkillSpector" },
  roots: [{ tool: "Claude Code", path: `${H}/.claude/skills`, exists: true }, { tool: "Shared", path: `${H}/.agents/skills`, exists: true }],
});

export const sampleMcp = (): McpPage => ({
  servers: [
    { server: { name: "github", agent: "Claude Code", agent_id: "claude", scope: "All projects", kind: "stdio", target: "npx", source: `${H}/.claude.json` }, measured: true, calls: 112, tools_seen: 9 },
    { server: { name: "postgres", agent: "Claude Code", agent_id: "claude", scope: "api-server", kind: "stdio", target: "psql-mcp", source: `${H}/.claude.json` }, measured: true, calls: 0, tools_seen: 0 },
    { server: { name: "linear", agent: "Claude Code", agent_id: "claude", scope: "All projects", kind: "http", target: "mcp.linear.app", source: `${H}/.claude.json` }, measured: true, calls: 18, tools_seen: 4 },
    { server: { name: "filesystem", agent: "Codex", agent_id: "codex", scope: "All projects", kind: "stdio", target: "npx", source: `${H}/.codex/config.toml` }, measured: false, calls: null, tools_seen: null },
  ],
  agents: 2, calls: 130, servers_used: 2, servers_used_unconfigured: 0, never_called: ["postgres"], sessions: 84, days: 30,
  context_note: "How much context each server adds depends on the tools it lists when a session starts. That is not written to disk, so it is not measured. Each tool a server offers costs tokens in every session, so a server you never call is the first to remove.",
});
export const sampleHooks = (): HooksPage => ({
  hooks: [
    { hook: { agent: "Claude Code", agent_id: "claude", event: "PostToolUse", matcher: "Edit|Write", command: 'prettier --check "$FILE"', kind: "command", source: `${H}/.claude/settings.json` }, runs: null, failed: 0, measured: true },
    { hook: { agent: "Claude Code", agent_id: "claude", event: "Stop", matcher: "", command: "~/bin/notify.sh done", kind: "command", source: `${H}/.claude/settings.json` }, runs: 64, failed: 3, measured: true },
    { hook: { agent: "Claude Code", agent_id: "claude", event: "PreToolUse", matcher: "Bash", command: "~/bin/guard-prod-db.sh", kind: "command", source: `${H}/.claude/settings.json` }, runs: null, failed: 0, measured: true },
  ],
  runs: 64, failures: 3, fail_rate: 3 / 64, sessions: 84, days: 30,
});
export const sampleBudgets = (): BudgetsPage => ({
  limits: { daily: 20, weekly: 100 }, agents: [{ id: "claude", name: "Claude Code", limit: 25 }, { id: "codex", name: "Codex", limit: null }, { id: "pi", name: "Pi", limit: null }],
  spend: { available: true, today: 12.4, week: 118.4, by_agent: { claude: 9.8, codex: 2.6 } }, caps: { daily: 100_000, weekly: 500_000, agent: 100_000 },
  note: "Budgets are a warning, not a block: Afterward never pauses or stops an agent.",
});

export const loadTools = (refresh = false) => call<ToolsPage>("agents", "tools", { refresh }, sampleTools);
export const loadRunning = () => call<Proc[]>("agents", "running", undefined, sampleProcs);
export const loadSkills = () => call<SkillsPage>("agents", "skills", undefined, sampleSkills);
export const loadMcp = () => call<McpPage>("agents", "mcp", undefined, sampleMcp);
export const loadHooks = () => call<HooksPage>("agents", "hooks", undefined, sampleHooks);
export const loadBudgets = () => call<BudgetsPage>("agents", "budgets", undefined, sampleBudgets);

// Small formatting helpers the shared format.ts does not cover.
const nf1 = new Intl.NumberFormat(undefined, { maximumFractionDigits: 1 });
const nf0 = new Intl.NumberFormat(undefined, { maximumFractionDigits: 0 });
export const num = (n: number) => nf0.format(n);
export const cpu = (n: number) => `${nf1.format(n)}%`;
export const money = (n: number) => new Intl.NumberFormat(undefined, { style: "currency", currency: "USD", currencyDisplay: "narrowSymbol", minimumFractionDigits: n % 1 === 0 ? 0 : 2 }).format(n);
export function dur(s: number): string {
  if (s >= 86_400) return `${Math.floor(s / 86_400)}d ${Math.floor((s % 86_400) / 3600)}h`;
  if (s >= 3600) return `${Math.floor(s / 3600)}h ${Math.floor((s % 3600) / 60)}m`;
  return `${Math.floor(s / 60)}m ${Math.floor(s % 60)}s`;
}
export const tilde = (p: string) => p.replace(/^\/(Users|home)\/[^/]+/, "~");
export const base = (p: string | null) => (p ? p.split(/[\\/]/).filter(Boolean).pop() ?? p : "");
