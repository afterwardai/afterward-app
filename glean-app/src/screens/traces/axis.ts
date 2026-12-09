// The sums behind the timeline: where each moment sits on the axis, and every count worth quoting.
import type { DetailBody, HelperStep, Span } from "./types";

/** A tool call by anyone: the agent you spoke to (`span`), or one of its helpers. */
export interface Call extends HelperStep { span: Span | null; helper: number | null; added: number; removed: number; turn: number }

export function allCalls(b: DetailBody): Call[] {
  return [
    ...b.turns.flatMap((t) => t.spans.map((s): Call => ({ ...s, span: s, helper: null }))),
    ...b.helpers.flatMap((h, i) => h.steps.map((s): Call => ({ ...s, span: null, helper: i, turn: h.turn, added: 0, removed: 0 }))),
  ];
}

/** Quiet stretches longer than this are folded away unless real time is asked for. */
const IDLE_MS = 30_000;
const FOLDED_MS = 8_000;

export type Interval = [number, number];

export const ms = (iso: string) => new Date(iso).getTime();
export const spanRange = (s: { at: string; ms: number }): Interval => [ms(s.at), ms(s.at) + s.ms];

/** Overlapping stretches joined, so two things at once are not counted twice. Joins across gaps up to `gap`. */
export function merge(list: Interval[], gap = 0): Interval[] {
  const out: Interval[] = [];
  for (const [a, b] of [...list].sort((x, y) => x[0] - y[0])) {
    const last = out[out.length - 1];
    if (last && a <= last[1] + gap) last[1] = Math.max(last[1], b);
    else out.push([a, b]);
  }
  return out;
}
export const total = (list: Interval[]) => merge(list).reduce((s, [a, b]) => s + b - a, 0);

export interface Axis {
  /** Position of a moment, 0 to 1. */
  at: (t: number) => number;
  /** Where quiet time was folded away, and how much of it. */
  breaks: { pos: number; ms: number }[];
  ticks: { pos: number; time: number }[];
}

/** Everything the log puts a time on. */
function moments(b: DetailBody): Interval[] {
  return [
    ...b.requests.map((q): Interval => [ms(q.from), ms(q.at)]),
    ...allCalls(b).map((s): Interval => (s.kind === "ask" ? [ms(s.at), ms(s.at)] : spanRange(s))),
    ...b.turns.map((t): Interval => [ms(t.at), ms(t.at)]),
  ];
}

/** When the log's last moment is. */
export const lastMoment = (b: DetailBody) => moments(b).reduce((t, [, z]) => Math.max(t, z), 0);

/** `from` cuts the axis off before that moment. */
export function axisOf(b: DetailBody, real: boolean, ticks: number, from = 0): Axis {
  const seen = moments(b).filter(([, z]) => z >= from).map(([a, z]): Interval => [Math.max(a, from), z]);
  const busy = merge(seen, real ? Number.MAX_SAFE_INTEGER : IDLE_MS);
  if (!busy.length) return { at: () => 0, breaks: [], ticks: [] };
  // Each busy stretch keeps its length; the quiet between two is a small fixed step.
  let used = 0;
  const parts = busy.map(([a, z], i) => {
    if (i) used += FOLDED_MS;
    const start = used;
    used += Math.max(z - a, 1000);
    return { a, z: Math.max(z, a + 1000), start };
  });
  const whole = used;
  const at = (t: number) => {
    let before = 0;
    for (const p of parts) {
      if (t < p.a) return Math.max(0, p.start - FOLDED_MS / 2) / whole;
      if (t <= p.z) return (p.start + t - p.a) / whole;
      before = p.start + p.z - p.a;
    }
    return Math.min(1, before / whole);
  };
  const marks = Array.from({ length: ticks + 1 }, (_, i) => {
    const w = (i / ticks) * whole;
    const p = [...parts].reverse().find((x) => x.start <= w) ?? parts[0];
    return { pos: i / ticks, time: Math.min(p.z, p.a + (w - p.start)) };
  });
  return { at, ticks: marks, breaks: parts.slice(1).map((p, i) => ({ pos: (p.start - FOLDED_MS / 2) / whole, ms: p.a - parts[i].z })) };
}

export const LANES: { kind: Span["kind"]; label: string }[] = [
  { kind: "shell", label: "Shell" }, { kind: "read", label: "Read" }, { kind: "search", label: "Search" }, { kind: "edit", label: "Edit" },
  { kind: "web", label: "Web" }, { kind: "agent", label: "Sent helpers" }, { kind: "mcp", label: "Connectors" },
  { kind: "plan", label: "Planning" }, { kind: "ask", label: "Asked you" }, { kind: "other", label: "Other" },
];

export interface ToolRow { name: string; calls: number; failed: number; denied: number; time: number; slowest: number }

export function toolRows(b: DetailBody): ToolRow[] {
  const rows = new Map<string, ToolRow>();
  for (const s of allCalls(b)) {
    const name = s.name.replace(/^mcp__/, "").replace(/__/g, ": ").replace(/^[0-9a-f-]{30,}/, "connector");
    const r = rows.get(name) ?? { name, calls: 0, failed: 0, denied: 0, time: 0, slowest: 0 };
    r.calls++;
    if (s.denied) r.denied++; else if (s.failed) r.failed++;
    r.time += s.ms;
    r.slowest = Math.max(r.slowest, s.ms);
    rows.set(name, r);
  }
  return [...rows.values()].sort((a, c) => c.calls - a.calls || c.time - a.time);
}

export function metrics(b: DetailBody) {
  const spans = allCalls(b);
  const own = b.requests.filter((q) => q.helper === null);
  const sum = (pick: (q: DetailBody["requests"][number]) => number) => b.requests.reduce((s, q) => s + pick(q), 0);
  const input = sum((q) => q.input), output = sum((q) => q.output), read = sum((q) => q.cache_read), write = sum((q) => q.cache_write);
  const sent = own.map((q) => q.input + q.cache_read + q.cache_write);
  const all = moments(b);
  const wall = all.length ? Math.max(...all.map((x) => x[1])) - Math.min(...all.map((x) => x[0])) : 0;
  return {
    wall,
    working: b.seconds * 1000,
    model: total(b.requests.map((q): Interval => [ms(q.from), ms(q.at)])),
    tools: total(spans.filter((s) => s.kind !== "ask").map(spanRange)),
    asking: total(spans.filter((s) => s.kind === "ask").map(spanRange)),
    requests: b.requests.length,
    calls: spans.length,
    failed: spans.filter((s) => s.failed && !s.denied).length,
    denied: spans.filter((s) => s.denied).length,
    helpers: b.helpers.length,
    helperCalls: spans.filter((s) => s.helper !== null).length,
    helperRequests: b.requests.length - own.length,
    helperCost: b.helpers.reduce((s, h) => s + h.cost, 0),
    helperTokens: b.helpers.reduce((s, h) => s + h.input + h.output + h.cache_read + h.cache_write, 0),
    parallel: b.requests.filter((q) => q.tools > 1).length,
    input, output, read, write,
    tokens: input + output + read + write,
    hit: input + read + write > 0 ? read / (input + read + write) : 0,
    saved: sum((q) => q.saved),
    peak: Math.max(0, ...sent),
    typical: sent.length ? [...sent].sort((a, c) => a - c)[Math.floor(sent.length / 2)] : 0,
    first: sent[0] ?? 0,
    cost: sum((q) => q.cost),
    costInput: sum((q) => q.cost_input), costOutput: sum((q) => q.cost_output), costRead: sum((q) => q.cost_read), costWrite: sum((q) => q.cost_write),
    added: b.files.reduce((s, f) => s + f.added, 0),
    removed: b.files.reduce((s, f) => s + f.removed, 0),
  };
}

/** Helpers laid on as few rows as possible without two of them overlapping. Past `most`, they share the last row. */
export function helperRows(b: DetailBody, most = 8): number[][] {
  const rows: { end: number; of: number[] }[] = [];
  b.helpers.map((h, i) => ({ i, from: ms(h.from), to: ms(h.to) })).sort((a, c) => a.from - c.from).forEach((h) => {
    let row = rows.find((r) => r.end <= h.from);
    if (!row && rows.length < most) rows.push((row = { end: 0, of: [] }));
    row ??= rows[rows.length - 1];
    row.of.push(h.i);
    row.end = Math.max(row.end, h.to);
  });
  return rows.map((r) => r.of);
}
