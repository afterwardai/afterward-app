// Realistic sample data so `pnpm dev` in a plain browser shows every Traces screen. Deterministic, no randomness.
import type { Activity, ChartDay, Detail, History, HistoryArgs, Live, LiveAgent, LogLine, Logs, Note, PromptRow, Prompts, SessionRow, Span, Stats, Request, Turn, Helper, HelperStep, Timeline, TimelineSession } from "./types";

const r = (i: number, k: number) => { const x = Math.sin(i * 12.9898 + k * 78.233) * 43758.5453; return x - Math.floor(x); };
const TITLES = ["Add retry with backoff to the billing webhook handler", "Add a CSV export to the orders table. Reuse the existing Table component.", "Make search faster",
  "Index orders by customer and status. The slow query is in src/api/orders.rs.", "Fix the flaky CI on Windows", "Rename the scratch workspace and update the README links",
  "Upgrade dependencies, then run cargo test and fix any type errors", "Write release notes for 0.2.2 from the merged PRs", "Refactor billing webhooks for idempotency",
  "Fix pagination when the cursor is empty in src/api/list.rs", "Add tests for the retry policy", "Migrate the queue to durable storage"];
const PROJECTS = ["api-server", "web-app", "mobile-app", "docs-site"];
const AGENTS = ["Claude", "Codex", "Pi", "OpenCode"];
const none: Note = { starred: false, verdict: 0, tags: [], text: "" };
const iso = (msAgo: number) => new Date(Date.now() - msAgo).toISOString();

const SAMPLE_OUTCOMES = [{ label: "PR merged", tone: "green" }, { label: "Pushed", tone: "green" }, { label: "Not committed", tone: "amber" }, { label: "PR open", tone: "blue" }, { label: "Committed", tone: "gray" }, { label: "No edits", tone: "gray" }];

const rowAt = (i: number): SessionRow => {
  const agent = i % 7 === 3 ? "Codex" : i % 11 === 5 ? "Pi" : i % 13 === 6 ? "OpenCode" : "Claude";
  const hoursAgo = i * 7 + r(i, 1) * 4, mins = 8 + r(i, 2) * 90, cost = 0.2 + r(i, 3) * 6;
  const claude = agent === "Claude", calls = 12 + Math.floor(r(i, 4) * 90);
  const project = PROJECTS[i % 4];
  return {
    id: `/Users/you/.claude/projects/-Users-you-${project}/sample-${i}.jsonl`, session_id: `sample-${i}`, agent, title: TITLES[i % TITLES.length], cwd: `/Users/you/Developer/${project}`, project,
    branch: `claude/task-${i}`, first: iso(hoursAgo * 3_600_000 + mins * 60_000), last: iso(hoursAgo * 3_600_000), cost, tokens: Math.floor(cost * 600_000), bytes: Math.floor(200_000 + r(i, 5) * 9_000_000),
    folder_exists: i % 9 !== 8, resumable: i % 9 !== 8, outcome: hoursAgo < 0.25 ? { label: "Running", tone: "blue" } : claude ? SAMPLE_OUTCOMES[i % SAMPLE_OUTCOMES.length] : { label: "Finished", tone: "gray" },
    prs: claude && i % 6 === 0 ? [{ number: 4521 + i, url: `https://github.com/you/${project}/pull/${4521 + i}`, state: "MERGED" }] : [],
    note: i === 1 ? { ...none, starred: true } : i === 4 ? { ...none, verdict: 1, tags: ["good prompt"] } : none,
    trace: claude ? { prompts: 2 + (i % 5), tool_calls: calls, tool_errors: r(i, 6) > 0.7 ? 1 + (i % 4) : 0, edits: 3 + (i % 12), files: 2 + (i % 6), peak_context: 40_000 + Math.floor(r(i, 7) * 160_000), loops: i % 9 === 0 ? 1 : 0, compactions: r(i, 8) > 0.8 ? 1 : 0,
      active_seconds: mins * 38, wait_seconds: mins * 14, last_text: "Done. The retry policy is in place with exponential backoff capped at 30 seconds, and the tests pass.", loop_note: i % 9 === 0 ? "Re-ran the same failing command 5 times: cargo test billing::retry_exhausts_after_five" : null,
      top_files: [["src/billing/retry.rs", 3 + (i % 4)], ["tests/retry_test.rs", 2], ["src/api/orders.rs", 1]] } : null,
  };
};

export const SAMPLE_ROWS: SessionRow[] = Array.from({ length: 40 }, (_, i) => rowAt(i));

function chart(): ChartDay[] {
  return Array.from({ length: 60 }, (_, d) => {
    const day = new Date(Date.now() - (59 - d) * 86_400_000).toISOString();
    const weekend = [0, 6].includes(new Date(day).getDay());
    return { day, counts: [weekend ? Math.floor(r(d, 1) * 3) : 2 + Math.floor(r(d, 1) * 9), Math.floor(r(d, 2) * 3), r(d, 3) > 0.8 ? 1 : 0, r(d, 4) > 0.7 ? 1 : 0] };
  });
}

function stats(period: number): Stats {
  const n = period === 1 ? 24 : Math.max(period, 2);
  const s = (k: number, scale: number) => Array.from({ length: n }, (_, i) => Math.round(scale * (0.3 + r(i, k)) * 100) / 100);
  const sessions = s(1, 5);
  return { period, hourly: period === 1, tokens: 31_000_000 * (period / 7), input: 80_000, output: 410_000, cache_read: 29_000_000, cache_write: 900_000, cost: 118.4 * (period / 7), sessions: Math.round(sessions.reduce((a, b) => a + b, 0)),
    active_seconds: 41_000 * (period / 7), tool_calls: 2140, tool_errors: 38, edits: 312, loops: 3, avg_cost: 3.4, fail_rate: 0.018, merged_prs: 9, cost_per_merged: 6.1,
    series: { tokens: s(2, 4_000_000), cost: s(3, 16), sessions, active: s(4, 6000), tool_calls: s(5, 300), errors: s(6, 6) } };
}

export function sampleHistory(a: HistoryArgs): History {
  const q = a.query.toLowerCase();
  // Other sample screens name files of their own: show the first sample session for them.
  const all = a.session ? [SAMPLE_ROWS.find((x) => x.id === a.session) ?? { ...SAMPLE_ROWS[0], id: a.session }] : SAMPLE_ROWS.filter((x) => (!a.project || x.project === a.project) && (!a.agent || x.agent === a.agent) && (!q || x.title.toLowerCase().includes(q) || x.project.toLowerCase().includes(q))
    && (a.mark === "any" || !a.mark || (a.mark === "starred" ? x.note.starred : a.mark === "good" ? x.note.verdict === 1 : a.mark === "bad" ? x.note.verdict === -1 : x.note.tags.length > 0))
    && (!a.folder_deleted || !x.folder_exists));
  const rows = all.slice(0, a.limit);
  return { total: SAMPLE_ROWS.length, shown: all.length, bytes: all.reduce((s, x) => s + x.bytes, 0), has_more: rows.length < all.length, agents: AGENTS, chart: chart(), rows, stats: stats(a.period), tags: ["good prompt", "slow"] };
}

type Kind = Span["kind"];
const SPAN_KINDS: [string, Kind, string, string, string, string, string][] = [
  // tool, kind, title, target, input, output, key
  ["Read", "read", "Read webhook.rs", "src/billing/webhook.rs", "src/billing/webhook.rs", "pub fn handle(event: Event) -> Result<()> {\n    // ...\n}", "Reading files"],
  ["Grep", "search", "Search for “retry”", "src/billing", "pattern: retry", "src/billing/retry.rs:12: fn retry_with_backoff", "Searching"],
  ["Read", "read", "Read retry.rs", "src/billing/retry.rs", "src/billing/retry.rs", "pub fn retry_with_backoff() {}", "Reading files"],
  ["Edit", "edit", "Edit retry.rs", "src/billing/retry.rs", "src/billing/retry.rs\n\n− let delay = 100;\n\n+ let delay = base.saturating_mul(2u32.pow(attempt)).min(MAX_DELAY);", "The file src/billing/retry.rs has been updated.", "Editing files"],
  ["Bash", "shell", "Run the billing tests", "cargo test billing", "cargo test billing", "running 14 tests\ntest billing::retry_backs_off ... ok\ntest billing::retry_exhausts_after_five ... FAILED\n\nfailures:\n    billing::retry_exhausts_after_five\n\nleft: 6, right: 5", "cargo test"],
  ["mcp__github__get_pull_request", "mcp", "github: get pull request", "", "{\n  \"number\": 4499,\n  \"owner\": \"acme\"\n}", "{\n  \"state\": \"open\",\n  \"checks\": \"passing\"\n}", "github tools"],
];
const SAYS = ["I will look at how the handler retries today before changing anything.", "", "", "The delay never grows, so I am replacing it with a capped backoff.", "Now the tests, to see whether the attempt count still holds.", ""];

export function sampleDetail(file: string): Detail {
  const row = SAMPLE_ROWS.find((x) => x.id === file) ?? SAMPLE_ROWS[0];
  let id = 0, offset = 0;
  const turns: Turn[] = ["Add retry with backoff to the billing webhook handler", "That failed, try the other approach", "Looks good, open a PR"].map((prompt, t) => {
    const seconds = 90 + t * 160 + r(t, 9) * 200;
    const spans: Span[] = Array.from({ length: 6 + t * 3 }, (_, k) => {
      const [name, kind, title, target, input, output, key] = SPAN_KINDS[k % SPAN_KINDS.length];
      const failed = name === "Bash" && (k + t) % 2 === 0;
      return { id: ++id, turn: t, name, kind, title, target, key, input, output, say: SAYS[k % SAYS.length], added: kind === "edit" ? 12 + k : 0, removed: kind === "edit" ? 3 : 0,
        at: iso(3_600_000 - (offset + k * 20) * 1000), ms: 400 + r(id, 1) * (name === "Bash" ? 48_000 : 4000), offset: offset + (k / 8) * seconds, failed, denied: false };
    });
    const turn: Turn = { id: t, at: iso(3_600_000 - offset * 1000), prompt, reply: t === 2 ? "Opened PR #4521. Checks are running." : "The retry policy is in place. One test failed: retry_exhausts_after_five expected 5 attempts and got 6. I will fix the counter.",
      seconds, offset, cost: 0.4 + r(t, 3) * 1.2, replies: 4 + t * 3, out_tokens: 4000 + t * 3200, in_tokens: 400_000 + t * 300_000, peak_context: 60_000 + t * 40_000, rss_peak: t === 0 ? null : 310e6 + t * 40e6, spans };
    offset += seconds;
    return turn;
  });
  const requests: Request[] = turns.flatMap((turn, t) => Array.from({ length: turn.replies }, (_, k) => {
    const start = new Date(turn.at).getTime() + (k / turn.replies) * turn.seconds * 1000;
    const read = 30_000 + (t * 12 + k) * 4_100, write = k === 0 ? 18_000 : 2_000 + Math.floor(r(k, t + 2) * 5000), input = 40 + Math.floor(r(k, t + 3) * 900), output = 200 + Math.floor(r(k, t + 4) * 2400);
    const cost = { cost_input: input * 3e-6, cost_output: output * 15e-6, cost_read: read * 3e-7, cost_write: write * 3.75e-6 };
    return { turn: t, from: new Date(start).toISOString(), at: new Date(start + 2000 + r(k, t + 5) * 9000).toISOString(), model: "claude-sonnet-5-5", input, output, cache_read: read, cache_write: write,
      ...cost, cost: cost.cost_input + cost.cost_output + cost.cost_read + cost.cost_write, saved: read * 2.7e-6, tools: k % 3 === 0 ? 2 : 1, helper: null };
  }));
  // Two helpers sent side by side during the second prompt.
  const sentAt = new Date(turns[1].at).getTime() + 20_000;
  const helpers: Helper[] = ["Find every caller of retry", "Check how other services back off"].map((label, i) => {
    const from = sentAt + i * 3000, to = from + 70_000 + i * 30_000;
    const mine: Request[] = Array.from({ length: 3 + i }, (_, k) => {
      const at = from + ((k + 1) / (4 + i)) * (to - from), read = 12_000 + k * 3000;
      const cost = { cost_input: 3000 * 8e-7, cost_output: 600 * 4e-6, cost_read: read * 8e-8, cost_write: 1000 * 1e-6 };
      return { turn: 1, from: new Date(at - 4000).toISOString(), at: new Date(at).toISOString(), model: "claude-haiku-5-5", input: 3000, output: 600, cache_read: read, cache_write: 1000,
        ...cost, cost: cost.cost_input + cost.cost_output + cost.cost_read + cost.cost_write, saved: read * 7.2e-7, tools: 2, helper: i };
    });
    requests.push(...mine);
    const steps: HelperStep[] = Array.from({ length: 5 + i * 3 }, (_, k) => ({ at: new Date(from + k * 8000).toISOString(), ms: 900 + r(k, i + 7) * 5000, kind: k % 2 ? "read" : "search", name: k % 2 ? "Read" : "Grep",
      title: k % 2 ? "Read retry.rs" : "Search for “backoff”", target: "src/billing", failed: i === 1 && k === 3, denied: false }));
    return { turn: 1, span: turns[1].spans[0].id, label, role: "Explore", model: "claude-haiku-5-5", from: new Date(from).toISOString(), to: new Date(to).toISOString(), requests: mine.length,
      input: 3000 * mine.length, output: 600 * mine.length, cache_read: mine.reduce((a, q) => a + q.cache_read, 0), cache_write: 1000 * mine.length, cost: mine.reduce((a, q) => a + q.cost, 0), steps };
  });
  requests.sort((a, b) => a.at.localeCompare(b.at));
  for (const t of turns) {
    const mine = requests.filter((q) => q.turn === t.id);
    t.cost = mine.reduce((a, q) => a + q.cost, 0);
    t.out_tokens = mine.reduce((a, q) => a + q.output, 0);
    t.in_tokens = mine.reduce((a, q) => a + q.input + q.cache_read + q.cache_write, 0);
  }
  return {
    file, agent: row.agent, readable: row.agent === "Claude", title: row.title, project: row.project, cwd: row.cwd, branch: row.branch, first: row.first, last: row.last, folder_exists: row.folder_exists, cost: row.cost, usual_cost: 1.9, tokens: row.tokens, outcome: row.outcome, made: { prs: row.prs, commits: row.prs.length ? 3 : 0, pushed: row.prs.length > 0 },
    facts: { last_text: "Opened PR #4521. Checks are running.", wait_seconds: 640, peak_context: 168_000, compactions: 1, loops: [{ what: "Re-ran the same failing command 4 times", detail: "cargo test billing::retry_exhausts_after_five", count: 4 }], context: Array.from({ length: 30 }, (_, i) => 14_000 + i * 5200), model_switches: 0, cache_hit_rate: 0.93 },
    detail: { turns, requests, helpers, compactions: [requests[Math.floor(requests.length * 0.6)].at], files: [{ path: "src/billing/retry.rs", edits: 3, added: 42, removed: 8 }, { path: "tests/retry_test.rs", edits: 2, added: 28, removed: 0 }], models: [{ model: "claude-sonnet-5-5", input: 40_000, output: 18_000, cache_read: 2_900_000, cache_write: 120_000, cost: row.cost }],
      seconds: offset, cost: turns.reduce((s, t) => s + t.cost, 0), tool_calls: id, failed: turns.reduce((s, t) => s + t.spans.filter((x) => x.failed).length, 0), model_calls: turns.reduce((s, t) => s + t.replies, 0) },
    note: row.note,
  };
}

export function samplePrompts(query: string, sort: string): Prompts {
  const rows: PromptRow[] = Array.from({ length: 60 }, (_, i) => {
    const text = i % 4 === 0 ? TITLES[i % TITLES.length] : ["Run the tests again", "Use the existing helper in src/util.rs", "That failed, try the other approach", "Looks good, open a PR"][i % 4];
    return { id: `p${i}`, file: SAMPLE_ROWS[i % 40].id, index: i % 4, text, project: PROJECTS[i % 4], session: TITLES[i % TITLES.length], at: iso(i * 5_400_000), words: text.split(" ").length, turns: 2 + Math.floor(r(i, 1) * 24), seconds: 30 + r(i, 2) * 1200,
      wait_before: r(i, 3) * 600, out_tokens: Math.floor(1000 + r(i, 4) * 30_000), in_tokens: Math.floor(200_000 + r(i, 5) * 4_000_000), peak_context: Math.floor(40_000 + r(i, 6) * 150_000), cost: r(i, 7) * 4 };
  });
  const q = query.toLowerCase();
  const list = rows.filter((x) => !q || x.text.toLowerCase().includes(q) || x.project.includes(q));
  if (sort === "longest") list.sort((a, b) => b.seconds - a.seconds); else if (sort === "replies") list.sort((a, b) => b.turns - a.turns);
  else if (sort === "tokens") list.sort((a, b) => b.out_tokens + b.in_tokens - a.out_tokens - a.in_tokens); else if (sort === "cost") list.sort((a, b) => b.cost - a.cost);
  return { total: rows.length, shown: list.length, days: 30, total_cost: rows.reduce((s, x) => s + x.cost, 0), has_more: false, rows: list,
    pattern: { file_turns: 6, plain_turns: 9, file_n: 24, plain_n: 36, median_words: 9, short_turns: 7, long_turns: 12, short_n: 30, long_n: 12 } };
}

export function sampleLogs(level: string, query: string, project: string, days: number, sort: string): Logs {
  const kinds: [LogLine["level"], string, string, string, string][] = [
    ["error", "cargo test failed", "Bash", "cd api-server && cargo test --all", "error[E0308]: mismatched types in src/billing/retry.rs"],
    ["error", "Edit failed: String to replace not found in a file", "Edit", "src/billing/retry.rs", "String to replace not found in src/billing/retry.rs"],
    ["warn", "You declined psql", "Bash", "psql -f migrations/0042_retry.sql", ""],
    ["error", "Hook failed: prettier --check", "Hook", "prettier --check src/export.ts", ""],
    ["info", "Context was compacted", "", "", ""],
    ["error", "The model API returned an error", "", "", ""],
  ];
  const q = query.toLowerCase();
  const all: [number, LogLine][] = Array.from({ length: 80 }, (_, i) => {
    const k = [0, 0, 0, 1, 1, 2, 3, 4, 5][i % 9], [lv, title, tool, what, why] = kinds[k];
    return [k, { id: `l${i}`, file: SAMPLE_ROWS[i % 40].id, at: iso(i * 1_900_000 + 60_000), level: lv, project: PROJECTS[(i + k) % 4], session: TITLES[i % TITLES.length], message: what ? `${tool} failed: ${what}` : title, tool, what, why }];
  });
  const within = all.filter(([, l]) => Date.now() - Date.parse(l.at) < days * 86_400_000);
  const shown = within.filter(([, l]) => (level === "all" || l.level === level) && (!project || l.project === project) && (!q || `${l.message} ${l.why} ${l.project}`.toLowerCase().includes(q)));
  const groups = kinds.flatMap(([lv, title, , , why], k) => {
    const mine = shown.filter(([x]) => x === k).map(([, l]) => l);
    return mine.length ? [{ key: `${lv}|${title}`, level: lv, title, why, count: mine.length, sessions: new Set(mine.map((l) => l.file)).size, projects: [...new Set(mine.map((l) => l.project))], first: mine[mine.length - 1].at, last: mine[0].at, recent: mine.slice(0, 6) }] : [];
  }).sort((a, b) => (sort === "recent" ? b.last.localeCompare(a.last) : b.count - a.count));
  const slots: [number, number][] = Array.from({ length: 48 }, () => [0, 0]);
  for (const [, l] of shown) slots[47 - Math.min(47, Math.floor(((Date.now() - Date.parse(l.at)) / (days * 86_400_000)) * 48))][l.level === "error" ? 0 : 1]++;
  return { total: within.length, shown: shown.length, days, errors: shown.filter(([, l]) => l.level === "error").length, slots, projects: [...PROJECTS.slice(0, 4)].sort(), found: groups.length, groups };
}

export function sampleTimeline(hours: number): Timeline {
  const to = Math.floor(Date.now() / 1000), from = to - hours * 3600;
  const live = sampleLive().agents.filter((a) => a.session_file);
  const make = (i: number, file: string, project: string, title: string, start: number, length: number): TimelineSession => {
    const first = to - Math.round(start * 3600), last = Math.min(to, first + Math.round(length * 3600));
    const cut = (t: number) => Math.max(from, Math.min(to, t));
    const mid = first + (last - first) * (0.4 + r(i, 1) * 0.2);
    return { file, title, agent: i % 5 === 4 ? "Codex" : "Claude", project, first, last, spans: ([[cut(first), cut(mid)], [cut(mid + (last - first) * 0.15), cut(last)]] as [number, number][]).filter(([a, b]) => b > a),
      cost: 0.4 + r(i, 2) * 30, outcome: ["PR merged", "PR open", "Committed", "Not committed", "No edits"][i % 5], tone: ["green", "blue", "gray", "amber", "gray"][i % 5], errors: Math.floor(r(i, 3) * 4) };
  };
  const running = live.map((a, i) => ({ ...make(i, a.session_file!, a.project, a.title!, [3.2, 1.4, 5, 2.1, 0.7, 1.5][i] ?? 1, [3.2, 1.3, 4.6, 2.1, 0.7, 1.5][i] ?? 1), outcome: "Running", tone: "blue" }));
  const past = Array.from({ length: 40 }, (_, i) => make(i + 7, SAMPLE_ROWS[i % 40].id, PROJECTS[i % 4], TITLES[i % TITLES.length], 2 + i * 4.1 + r(i, 4) * 3, 0.3 + r(i, 5) * 2.5));
  const sessions = [...running, ...past].filter((s) => s.last >= from);
  return { from, to, total: sessions.length, sessions };
}

export function sampleLive(): Live {
  const a = (pid: number, project: string, state: LiveAgent["state"], cpu: number, rss: number, title: string, git: LiveAgent["git"]): LiveAgent => ({
    pid, ppid: 1, kind: "Claude Code", is_mcp: false, elapsed: 3600 + pid, cpu, rss, cwd: `/Users/you/Developer/${project}`, project, command: "claude --resume", busy_children: cpu > 3, state, title, cost: 1.2 + pid / 1000,
    session_file: `/Users/you/.claude/projects/-${project}/s${pid}.jsonl`, last_event: iso(state === "working" ? 4000 : 400_000), orphaned: false, git, name: "", activity: null, memory: Array.from({ length: 30 }, (_, i) => [i, rss * (0.8 + r(i + pid, 1) * 0.3)] as [number, number]),
  });
  const act = (doing: string, kind: Activity["kind"], target: string, extra: Partial<Activity> = {}): Activity => ({
    doing, kind, target, ask: null, prompt: null, reply: null, helpers: 0, tools: 14, errors: 0, recent: [
      { kind: "read", title: "Read handler.rs", target: "src/billing/handler.rs", failed: false },
      { kind: "search", title: "Search for “retry”", target: "src", failed: false },
      { kind: "edit", title: "Edit handler.rs", target: "src/billing/handler.rs", failed: false },
      { kind: "shell", title: "Run the tests", target: "cargo test billing", failed: true },
      { kind, title: doing, target, failed: false },
    ], ...extra,
  });
  const agents = [a(40321, "api-server", "working", 38, 640e6, "Add retry with backoff to the billing webhook handler", { branch: "claude/retry", dirty: 4, ahead: 0, has_upstream: true, summary: "4 uncommitted", tone: "amber" }),
      a(40377, "web-app", "needs_input", 0.2, 410e6, "Add a CSV export to the orders table", { branch: "claude/csv", dirty: 0, ahead: 2, has_upstream: true, summary: "2 unpushed", tone: "amber" }),
      a(39980, "docs-site", "idle", 0, 280e6, "Write release notes for 0.2.2", { branch: "main", dirty: 0, ahead: 0, has_upstream: true, summary: "Clean and pushed", tone: "green" }),
      { ...a(39711, "web-app", "idle", 0, 610e6, "", null), title: null, cost: null, session_file: null, cwd: "/Users/you/Developer/web-app/.claude/worktrees/quiet-river" },
      a(40410, "api-server", "working", 22, 520e6, "Move rate limits into the gateway config", { branch: "claude/limits", dirty: 9, ahead: 1, has_upstream: true, summary: "9 uncommitted, 1 unpushed", tone: "amber" }),
      a(40455, "mobile", "needs_input", 0.1, 350e6, "Fix the login crash on Android 15", { branch: "fix/login", dirty: 2, ahead: 0, has_upstream: false, summary: "2 uncommitted, no upstream", tone: "amber" }),
      a(40490, "mobile", "working", 12, 300e6, "Add dark mode to settings", { branch: "claude/dark", dirty: 5, ahead: 0, has_upstream: true, summary: "5 uncommitted", tone: "amber" })];
  const doing: Record<number, Activity> = {
    40321: act("Run the tests", "shell", "cargo test billing::retry", { prompt: "Add retry with backoff to the billing webhook handler. Cap it at 5 tries.", errors: 1 }),
    40377: act("Ask you a question", "ask", "", { ask: "Should the export include cancelled orders, or only paid ones?", prompt: "Add a CSV export to the orders table" }),
    39980: act("Wrote a reply", "reply", "", { reply: "Release notes are in CHANGELOG.md under 0.2.2. I left the date blank for you to fill in.", prompt: "Write release notes for 0.2.2" }),
    40410: act("Look for every caller of RateLimit::new", "agent", "Explore", { helpers: 2, tools: 31, prompt: "Move rate limits into the gateway config so ops can change them without a deploy" }),
    40455: act("Delete the build cache", "shell", "rm -rf android/app/build", { prompt: "Fix the login crash on Android 15", errors: 2 }),
    40490: act("Edit SettingsScreen.tsx", "edit", "src/screens/SettingsScreen.tsx", { prompt: "Add dark mode to settings" }),
  };
  for (const x of agents) x.activity = doing[x.pid] ?? null;
  // A busy machine, for trying the Swarm view at scale: localStorage["sample-crowd"] = "1".
  let crowd = false;
  try { crowd = localStorage.getItem("sample-crowd") === "1"; } catch { /* blocked */ }
  if (crowd) {
    const more: [string, LiveAgent["state"], string, string, Activity["kind"], string, number, number][] = [
      ["api-server", "working", "Split the orders service into read and write paths", "Edit orders/write.rs", "edit", "src/orders/write.rs", 3, 0],
      ["api-server", "idle", "Bump tokio to 1.48", "Wrote a reply", "reply", "", 0, 1],
      ["web-app", "working", "Virtualize the orders table", "Run the dev server", "shell", "pnpm dev", 6, 0],
      ["web-app", "working", "Move forms to react-hook-form", "Search for “useForm”", "search", "src", 2, 0],
      ["web-app", "needs_input", "Remove the legacy checkout", "Delete 14 files under src/legacy", "shell", "git rm -r src/legacy", 0, 0],
      ["mobile", "working", "Cache images on disk", "Read ImageCache.kt", "read", "android/app/src/ImageCache.kt", 1, 0],
      ["infra", "working", "Move staging to the new VPC", "Plan the Terraform change", "shell", "terraform plan -out plan.tfplan", 2, 0],
      ["infra", "working", "Alert when the queue backs up", "Edit alerts.yaml", "edit", "monitoring/alerts.yaml", 1, 0],
      ["infra", "unknown", "", "", "other", "", 0, 0],
      ["data", "working", "Backfill daily revenue for November", "Look for slow queries", "agent", "Explore", 0, 0],
      ["data", "idle", "Explain the churn drop in week 47", "Wrote a reply", "reply", "", 0, 0],
      ["docs-site", "working", "Rewrite the quickstart", "Fetch docs.stripe.com", "web", "https://docs.stripe.com/webhooks", 4, 2],
    ];
    more.forEach(([project, state, title, doing, kind, target, dirty, ahead], i) => {
      const pid = 41000 + i * 7;
      const x = a(pid, project, state, state === "working" ? 8 + i : 0, (200 + i * 37) * 1e6, title, project === "infra" && i === 8 ? null : { branch: `claude/${i}`, dirty, ahead, has_upstream: true, summary: dirty ? `${dirty} uncommitted` : ahead ? `${ahead} unpushed` : "Clean and pushed", tone: dirty || ahead ? "amber" : "green" });
      if (!title) { x.title = null; x.kind = "Codex"; x.session_file = null; x.cost = null; }
      else x.activity = act(doing, kind, target, { helpers: kind === "agent" ? 3 : 0, errors: i % 4 === 1 ? 1 : 0, prompt: title, reply: kind === "reply" ? "Done. Summary is in the PR description." : null });
      agents.push(x);
    });
  }
  return {
    agents,
    mcp: [{ ...a(40100, "api-server", "unknown", 0.2, 52e6, "", null), kind: "MCP server", is_mcp: true, command: "npx -y mcp-server-postgres", name: "mcp-server-postgres", orphaned: false, title: null, cost: null, session_file: null, memory: [] },
      { ...a(40101, "web-app", "unknown", 0, 38e6, "", null), kind: "MCP server", is_mcp: true, command: "npx -y mcp-server-github", name: "mcp-server-github", orphaned: true, title: null, cost: null, session_file: null, memory: [] },
      { ...a(40102, "docs-site", "unknown", 0, 36e6, "", null), kind: "MCP server", is_mcp: true, command: "npx -y mcp-server-github", name: "mcp-server-github", orphaned: false, title: null, cost: null, session_file: null, memory: [] }],
    groups: [{ name: "rustc", processes: 4, rss: 2.2e9, cpu: 140, dev: true }, { name: "node", processes: 9, rss: 700e6, cpu: 6, dev: true }, { name: "Cursor", processes: 12, rss: 1.4e9, cpu: 9, dev: true }],
    machine: { memory_total: 64e9, memory_used: 47e9, swap_used: 6.4e9 }, working: 3, needs_input: 2, at: new Date().toISOString(),
  };
}
