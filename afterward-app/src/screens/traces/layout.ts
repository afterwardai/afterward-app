// How a session's steps are laid out for reading. Pure: no React here.
import type { DetailBody, Span, Turn } from "./types";

export type Filter = "all" | "failed" | "changes" | "slow";
export const SLOW_MS = 30_000;

export type Row =
  | { k: "turn"; id: string; turn: Turn }
  | { k: "say"; id: string; turn: Turn; text: string; next: string }
  | { k: "step"; id: string; turn: Turn; span: Span; nested: boolean }
  | { k: "group"; id: string; turn: Turn; spans: Span[]; open: boolean };

export const stepId = (t: number, i: number) => `t${t}s${i}`;

/** Looking around: worth one line together, not one each. */
const quiet = (s: Span) => !s.failed && s.ms < SLOW_MS && (s.kind === "read" || s.kind === "search" || s.kind === "plan");

export function groupLabel(spans: Span[]): string {
  const n = (k: Span["kind"]) => spans.filter((s) => s.kind === k).length;
  const parts = [
    n("read") && `read ${n("read")} file${n("read") === 1 ? "" : "s"}`,
    n("search") && `searched ${n("search")} time${n("search") === 1 ? "" : "s"}`,
    n("plan") && `updated the plan${n("plan") > 1 ? ` ${n("plan")} times` : ""}`,
  ].filter(Boolean).join(", ");
  return parts.charAt(0).toUpperCase() + parts.slice(1);
}

export interface Query { filter: Filter; find: string; folded: Set<number>; opened: Set<string> }

const matches = (s: Span, filter: Filter, find: string) =>
  (filter === "all" || (filter === "failed" && s.failed) || (filter === "changes" && s.kind === "edit") || (filter === "slow" && s.ms >= SLOW_MS)) &&
  (!find || [s.title, s.target, s.say, s.name, s.output].some((x) => x.toLowerCase().includes(find)));

export function rowsOf(b: DetailBody, q: Query): Row[] {
  const out: Row[] = [];
  const find = q.find.trim().toLowerCase();
  const narrowed = q.filter !== "all" || !!find;
  for (const turn of b.turns) {
    const keep = turn.spans.map((s, i) => ({ s, i })).filter(({ s }) => !narrowed || matches(s, q.filter, find));
    if (narrowed && !keep.length) continue;
    out.push({ k: "turn", id: `t${turn.id}`, turn });
    if (!narrowed && q.folded.has(turn.id)) continue;
    for (let at = 0; at < keep.length; ) {
      const { s, i } = keep[at];
      if (s.say) out.push({ k: "say", id: `t${turn.id}n${i}`, turn, text: s.say, next: stepId(turn.id, i) });
      // A run of quiet steps ends where the agent speaks again.
      let end = at;
      while (!narrowed && end < keep.length && quiet(keep[end].s) && (end === at || !keep[end].s.say)) end++;
      if (end - at >= 3) {
        const id = `t${turn.id}g${i}`, open = q.opened.has(id);
        out.push({ k: "group", id, turn, spans: keep.slice(at, end).map((x) => x.s), open });
        if (open) for (const x of keep.slice(at, end)) out.push({ k: "step", id: stepId(turn.id, x.i), turn, span: x.s, nested: true });
        at = end;
      } else {
        out.push({ k: "step", id: stepId(turn.id, i), turn, span: s, nested: false });
        at++;
      }
    }
  }
  return out;
}

/** The time a turn's steps span, worked out once per turn: asking for it on every row made long turns quadratic. */
const WALLS = new WeakMap<Turn, { start: number; wall: number }>();
function wallOf(turn: Turn) {
  let w = WALLS.get(turn);
  if (!w) {
    const start = Date.parse(turn.at);
    let wall = 1000;
    for (const x of turn.spans) wall = Math.max(wall, Date.parse(x.at) + x.ms - start);
    WALLS.set(turn, w = { start, wall });
  }
  return w;
}

/** Where a step sat inside its turn, as fractions of the time the turn's steps spanned. */
export function timing(turn: Turn, s: Span): { left: number; width: number } {
  const { start, wall } = wallOf(turn);
  const left = Math.min(1, Math.max(0, (Date.parse(s.at) - start) / wall));
  return { left, width: Math.min(1 - left, s.ms / wall) };
}

/** The line of a failure worth reading first. */
export function errorLine(s: Span): string {
  const lines = s.output.split("\n").map((l) => l.trim()).filter((l) => l && !/^…?exit code \d+$/i.test(l));
  if (s.denied) return "You declined this.";
  return lines.find((l) => /\b(error|failed|fatal|not found|denied|panic|exception|cannot|refused)\b/i.test(l)) ?? lines[lines.length - 1] ?? "No output.";
}

export const allSteps = (b: DetailBody) => b.turns.flatMap((t) => t.spans.map((s, i) => ({ turn: t, span: s, id: stepId(t.id, i) })));

/** Time by kind of action, longest first. */
export function timeByKey(b: DetailBody) {
  const by = new Map<string, { key: string; ms: number; count: number; failed: number }>();
  for (const { span: s } of allSteps(b)) {
    const g = by.get(s.key) ?? { key: s.key, ms: 0, count: 0, failed: 0 };
    g.ms += s.ms; g.count++; if (s.failed) g.failed++;
    by.set(s.key, g);
  }
  return [...by.values()].sort((a, c) => c.ms - a.ms);
}

/** The same command run again and again: often a sign of going in circles. */
export function repeats(b: DetailBody) {
  const by = new Map<string, { what: string; count: number; failed: number; id: string }>();
  for (const { span: s, id } of allSteps(b)) {
    if (s.kind !== "shell" || !s.target) continue;
    const g = by.get(s.target) ?? { what: s.target, count: 0, failed: 0, id };
    g.count++; if (s.failed) g.failed++;
    by.set(s.target, g);
  }
  return [...by.values()].filter((g) => g.count >= 3).sort((a, c) => c.failed - a.failed || c.count - a.count);
}

/** The same step failing the same way is one thing to read, with a count. */
export function failureGroups(list: { span: Span; id: string }[]) {
  const by = new Map<string, { title: string; line: string; count: number; id: string }>();
  for (const { span: s, id } of list) {
    const line = errorLine(s), key = `${s.title}\n${line}`;
    const g = by.get(key) ?? { title: s.title, line, count: 0, id };
    g.count++;
    by.set(key, g);
  }
  return [...by.values()];
}
