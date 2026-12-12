// The waterfall: every prompt, the steps under it and the helpers it sent, each as a bar on one time axis.
// Pure: no React here. The axis comes from axis.ts, so quiet stretches fold the same way as on the Timeline tab.
import { merge, ms, spanRange, type Axis, type Interval } from "./axis";
import type { DetailBody, Helper, HelperStep, Span, Turn } from "./types";

export const SLOW_MS = 30_000;
/** Only a step this long is worth a "Slowest" tag. */
const TAG_MS = 10_000;

export type Tag = "Slowest" | "Failed" | "Declined";

interface Base {
  id: string;
  depth: 0 | 1 | 2 | 3;
  label: string;
  /** A second line: the command, the file, the role. */
  sub: string;
  from: number;
  to: number;
  /** Has rows under it, and so can fold. */
  kids: number;
  open: boolean;
  failed: boolean;
  tag?: Tag;
}
export type WfRow =
  | (Base & { k: "turn"; turn: Turn; index: number })
  | (Base & { k: "step"; turn: Turn; span: Span; step: string })
  | (Base & { k: "helper"; turn: Turn; helper: Helper; index: number })
  | (Base & { k: "hstep"; helper: Helper; step: HelperStep });

export const stepKey = (turn: number, i: number) => `t${turn}s${i}`;

/** Where a turn's activity ends: its last step, model request or the prompt itself. */
export function turnEnd(b: DetailBody, t: Turn, index: number): number {
  let end = ms(t.at);
  for (const s of t.spans) end = Math.max(end, ms(s.at) + s.ms);
  for (const q of b.requests) if (q.turn === index) end = Math.max(end, ms(q.at));
  for (const h of b.helpers) if (h.turn === index) end = Math.max(end, ms(h.to));
  return end;
}

/** Stretches inside a turn that nothing accounts for: no step, no model request, no helper. Only those wide enough to see. */
export function untracked(b: DetailBody, t: Turn, index: number, axis: Axis, least = 0.02): Interval[] {
  const start = ms(t.at), end = turnEnd(b, t, index);
  const covered = merge([
    ...t.spans.map((s) => (s.kind === "ask" ? ([ms(s.at), ms(s.at)] as Interval) : spanRange(s))),
    ...b.requests.filter((q) => q.turn === index).map((q): Interval => [ms(q.from), ms(q.at)]),
    ...b.helpers.filter((h) => h.turn === index).map((h): Interval => [ms(h.from), ms(h.to)]),
  ]);
  const gaps: Interval[] = [];
  let at = start;
  for (const [a, z] of covered) {
    if (a > at) gaps.push([at, Math.min(a, end)]);
    at = Math.max(at, z);
  }
  if (end > at) gaps.push([at, end]);
  return gaps.filter(([a, z]) => axis.at(z) - axis.at(a) >= least);
}

export interface Build {
  rows: WfRow[];
  /** The one slowest step across the whole session, if it is long enough to name. */
  slowest: string | null;
}

/** The steps a turn shows, with helpers under the step that sent them (or at the end of the turn when none is known). */
export function rowsOf(b: DetailBody, folded: Set<string>, only: "all" | "failed" | "slow" = "all"): Build {
  let slowest: { id: string; ms: number } | null = null;
  b.turns.forEach((t) => t.spans.forEach((s, i) => { if (s.kind !== "ask" && s.ms >= TAG_MS && (!slowest || s.ms > slowest.ms)) slowest = { id: stepKey(t.id, i), ms: s.ms }; }));
  const rows: WfRow[] = [];
  const keep = (s: Span | HelperStep) => only === "all" || (only === "failed" ? s.failed : s.ms >= SLOW_MS);

  b.turns.forEach((turn, index) => {
    const sent = b.helpers.map((h, hi) => ({ h, hi })).filter(({ h }) => h.turn === index);
    const own = turn.spans.map((s, i) => ({ s, i })).filter(({ s }) => keep(s) || sent.some(({ h }) => h.span === s.id && h.steps.some(keep)));
    if (only !== "all" && !own.length && !sent.some(({ h }) => h.steps.some(keep))) return;
    const id = `t${turn.id}`;
    const open = !folded.has(id);
    const bad = turn.spans.filter((s) => s.failed && !s.denied).length;
    rows.push({
      k: "turn", id, depth: 0, turn, index, label: turn.prompt.trim().split("\n")[0] || `Prompt ${index + 1}`, sub: bad ? `${bad} failed` : "",
      from: ms(turn.at), to: Math.max(turnEnd(b, turn, index), ms(turn.at) + 1000), kids: turn.spans.length, open, failed: false,
    });
    if (!open) return;
    const placed = new Set<number>();
    const push = (h: Helper, hi: number, depth: 1 | 2) => {
      if (placed.has(hi)) return;
      placed.add(hi);
      const hid = `${id}h${hi}`, hopen = !folded.has(hid);
      const bad = h.steps.some((x) => x.failed && !x.denied);
      rows.push({ k: "helper", id: hid, depth, turn, helper: h, index: hi, label: h.label || "Helper", sub: [h.role, h.model.replace(/^claude-/, "")].filter(Boolean).join(" · "), from: ms(h.from), to: Math.max(ms(h.to), ms(h.from) + 1000), kids: h.steps.length, open: hopen, failed: bad });
      if (!hopen) return;
      h.steps.forEach((x, k) => {
        if (!keep(x)) return;
        rows.push({ k: "hstep", id: `${hid}s${k}`, depth: (depth + 1) as 2 | 3, helper: h, step: x, label: x.title, sub: x.target && x.target !== x.title ? x.target : "", from: ms(x.at), to: ms(x.at) + Math.max(x.ms, 1), kids: 0, open: false, failed: x.failed && !x.denied, tag: x.denied ? "Declined" : x.failed ? "Failed" : undefined });
      });
    };
    for (const { s, i } of own) {
      const step = stepKey(turn.id, i);
      const here = sent.filter(({ h }) => h.span === s.id);
      const unfolded = !folded.has(step);
      rows.push({
        k: "step", id: step, depth: 1, turn, span: s, step, label: s.title, sub: s.target && s.target !== s.title ? s.target : "",
        from: ms(s.at), to: ms(s.at) + Math.max(s.ms, 1), kids: here.length, open: here.length > 0 && unfolded, failed: s.failed && !s.denied,
        tag: s.denied ? "Declined" : s.failed ? "Failed" : step === slowest?.id ? "Slowest" : undefined,
      });
      if (here.length && unfolded) for (const { h, hi } of here) push(h, hi, 2);
    }
    // Helpers that no step of this turn claims still belong to it. One whose step is folded stays hidden with it.
    const claimed = new Set(turn.spans.map((x) => x.id));
    for (const { h, hi } of sent) if (h.span === null || !claimed.has(h.span)) push(h, hi, 1);
  });
  return { rows, slowest: (slowest as { id: string } | null)?.id ?? null };
}
/** How many turns to open by default: all of them while the picture stays readable, else only those with something wrong. */
export function startFolded(b: DetailBody): Set<string> {
  const out = new Set<string>();
  const steps = b.turns.reduce((n, t) => n + t.spans.length, 0);
  if (steps <= 80) return out;
  for (const t of b.turns) if (!t.spans.some((s) => s.failed && !s.denied)) out.add(`t${t.id}`);
  return out;
}

/** The row above this one in the tree: its parent. */
export function parentOf(rows: WfRow[], id: string): string | null {
  const at = rows.findIndex((r) => r.id === id);
  if (at < 0) return null;
  for (let i = at - 1; i >= 0; i--) if (rows[i].depth < rows[at].depth) return rows[i].id;
  return null;
}
