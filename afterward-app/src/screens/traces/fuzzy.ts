// One search over Traces. Mirrors afterward-core::traces::search (search.rs): the desktop app asks Rust, which keeps an index
// of every session log. In a plain browser this port answers from the sample data instead, with the same ranking.
import { SAMPLE_ROWS, sampleDetail, sampleLive, sampleLogs, samplePrompts } from "./sample";
import type { LiveAgent } from "./types";

export type HitKind = "session" | "prompt" | "live" | "log";
export type Tier = "exact" | "prefix" | "word_prefix" | "substring" | "subsequence" | "typo";
export type Range = [number, number];
export interface HitOpen { page: "history" | "logs" | "live"; session?: string; problem?: string }
/** Ranges count characters (code points), not UTF-16 units: split text with `Array.from` before using them. */
export interface Hit {
  kind: HitKind; id: string; title: string; title_ranges: Range[]; subtitle: string;
  field: string | null; snippet: string | null; snippet_ranges: Range[]; at: string | null; tier: Tier; score: number; open: HitOpen;
}
export interface HitGroup { kind: HitKind; label: string; total: number; hits: Hit[] }
export interface SearchResults { query: string; total: number; took_ms: number; groups: HitGroup[] }

// MARK: matching one word

const TIERS: Tier[] = ["typo", "subsequence", "substring", "word_prefix", "prefix", "exact"];
const tierN = (t: Tier) => TIERS.indexOf(t) + 1;
interface Match { tier: Tier; bonus: number; ranges: Range[] }

/** Text folded to lower case character for character, so positions line up with what is shown. */
export class Text {
  shown: string; low: string[]; set: Set<string>;
  constructor(s: string, cap: number) {
    const words = s.split(/\s+/).filter(Boolean);
    const out: string[] = [];
    for (const w of words) {
      if (out.length >= cap) break;
      if (out.length) out.push(" ");
      for (const c of Array.from(w)) { if (out.length >= cap) break; out.push(c); }
    }
    this.shown = out.join("");
    this.low = out.map((c) => { const l = c.toLowerCase(); return Array.from(l).length === 1 ? l : c; });
    this.set = new Set(this.low);
  }
  get length() { return this.low.length; }
}

const alnum = (c: string) => /[\p{L}\p{N}]/u.test(c);
const wordStart = (t: string[], i: number) => i === 0 || (!alnum(t[i - 1]) && alnum(t[i])) || (!alnum(t[i - 1]) && !alnum(t[i]));
const early = (pos: number) => 999 - Math.min(pos, 999);
const typosAllowed = (m: number) => (m <= 2 ? 0 : m <= 5 ? 1 : 2);
const same = (a: string[], b: string[], at = 0) => b.every((c, i) => a[at + i] === c);

export function matchTerm(text: Text, term: Text): Match | null {
  const t = text.low, q = term.low, n = t.length, m = q.length;
  if (!m || !n) return null;
  const missing = new Set(q.filter((c) => !text.set.has(c))).size;
  const typos = typosAllowed(m);
  if (missing > typos || m > n + typos) return null;
  if (missing === 0 && m <= n) {
    if (n === m && same(t, q)) return { tier: "exact", bonus: 999, ranges: [[0, m]] };
    if (same(t, q)) return { tier: "prefix", bonus: Math.floor((999 * m) / n), ranges: [[0, m]] };
    let first = -1;
    for (let i = 1; i <= n - m; i++) {
      if (!same(t, q, i)) continue;
      if (wordStart(t, i)) return { tier: "word_prefix", bonus: early(i), ranges: [[i, i + m]] };
      if (first < 0) first = i;
    }
    if (first >= 0) return { tier: "substring", bonus: early(first), ranges: [[first, first + m]] };
    if (m >= 2) { const s = subsequence(t, q); if (s) return s; }
  }
  return typos > 0 ? typo(t, q, typos) : null;
}

function subsequence(t: string[], q: string[]): Match | null {
  const n = t.length, m = q.length, widest = m * 3 + 6;
  let best: { score: number; pos: number[] } | null = null;
  let from = 0;
  for (let tried = 0; tried < 8; tried++) {
    const s = t.indexOf(q[0], from);
    if (s < 0) break;
    from = s + 1;
    let j = 0, end = -1;
    for (let i = s; i < n; i++) if (t[i] === q[j] && ++j === m) { end = i; break; }
    if (end < 0) break;
    const pos = new Array<number>(m);
    for (let i = end, k = m - 1; k >= 0; i--) if (t[i] === q[k]) pos[k--] = i;
    const span = pos[m - 1] - pos[0] + 1;
    if (span > widest) continue;
    const starts = pos.filter((p) => wordStart(t, p)).length;
    if (m <= 3 && starts < m) continue; // two or three scattered letters match anything: only as initials
    let joined = 0;
    for (let k = 1; k < m; k++) if (pos[k] === pos[k - 1] + 1) joined++;
    const score = Math.max(0, Math.min(999, 500 + 70 * starts + 40 * joined - 6 * (span - m) - Math.floor(Math.min(pos[0], 200) / 4)));
    if (!best || score > best.score) best = { score, pos };
  }
  return best && { tier: "subsequence", bonus: best.score, ranges: runs(best.pos) };
}

function runs(pos: number[]): Range[] {
  const out: Range[] = [];
  for (const p of pos) { const l = out[out.length - 1]; if (l && l[1] === p) l[1] = p + 1; else out.push([p, p + 1]); }
  return out;
}

function typo(t: string[], q: string[], most: number): Match | null {
  const m = q.length;
  let best: [number, number, number] | null = null;
  for (let i = 0; i < t.length;) {
    if (!alnum(t[i])) { i++; continue; }
    const s = i;
    while (i < t.length && alnum(t[i])) i++;
    const word = t.slice(s, i);
    const lengths: number[] = [];
    for (let k = Math.max(1, m - 1); k <= Math.min(m + 1, word.length); k++) lengths.push(k);
    lengths.sort((a, b) => Math.abs(a - m) - Math.abs(b - m));
    for (const k of lengths) {
      const d = edits(q, word.slice(0, k), most);
      if (d > 0 && d <= most && (d < 2 || word[0] === q[0]) && (!best || d < best[0])) best = [d, s, k];
    }
    if (best && best[0] === 1) break;
  }
  if (!best) return null;
  const [d, s, k] = best;
  return { tier: "typo", bonus: Math.max(0, 999 - 300 * d - Math.min(s, 300)), ranges: [[s, s + k]] };
}

export function edits(a: string[], b: string[], most: number): number {
  const n = a.length, m = b.length;
  if (Math.abs(n - m) > most) return most + 1;
  let prev2 = new Array<number>(m + 1).fill(0), prev = Array.from({ length: m + 1 }, (_, j) => j), cur = new Array<number>(m + 1).fill(0);
  for (let i = 1; i <= n; i++) {
    cur[0] = i;
    let low = i;
    for (let j = 1; j <= m; j++) {
      let v = Math.min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
      if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) v = Math.min(v, prev2[j - 2] + 1);
      cur[j] = v; low = Math.min(low, v);
    }
    if (low > most) return most + 1;
    [prev2, prev, cur] = [prev, cur, prev2];
  }
  return prev[m];
}

// MARK: documents

interface Field { label: string; weight: number; text: Text }
export interface Doc { kind: HitKind; id: string; subtitle: string; at: string | null; open: HitOpen; fields: Field[] }

const LONG = 1500, SHORT = 300, NAMES = 70;
const LABELS: Record<HitKind, string> = { session: "Sessions", prompt: "Prompts", live: "Running now", log: "Logs" };
const join = (parts: (string | null | undefined)[]) => parts.filter(Boolean).join(" · ");

/** Fields for one document, the title first; empty and repeated texts are left out. */
function fields(title: [string, number, string], rest: [string, number, string | null | undefined, number?][]): Field[] {
  const out: Field[] = [{ label: title[0], weight: title[1], text: new Text(title[2], LONG) }];
  const seen = new Set([out[0].text.low.join("")]);
  for (const [label, weight, s, cap] of rest) {
    if (!s) continue;
    const text = new Text(s, cap ?? SHORT), key = text.low.join("");
    if (text.length && !seen.has(key)) { seen.add(key); out.push({ label, weight, text }); }
  }
  return out;
}

export function liveDoc(a: LiveAgent): Doc {
  const x = a.activity;
  return {
    kind: "live", id: String(a.pid), at: a.last_event,
    subtitle: join([{ working: "Working", needs_input: "Waiting for you", idle: "Idle", unknown: "Running" }[a.state], a.kind, a.project]),
    open: a.session_file ? { page: "history", session: a.session_file } : { page: "live" },
    fields: fields(["Title", 90, a.title || a.name || a.kind], [
      ["Project", 70, a.project], ["Agent", 40, a.kind], ["Folder", 50, a.cwd], ["Branch", 70, a.git?.branch],
      ["Step", 60, x?.doing], ["Step", 60, x?.target], ["Question", 70, x?.ask, LONG], ["Prompt", 75, x?.prompt, LONG], ["Reply", 50, x?.reply, LONG],
      ...(x?.recent ?? []).flatMap((s): [string, number, string][] => [["Step", 55, s.title], ["Step", 55, s.target]]),
      ["Command", 45, a.command],
    ]),
  };
}

function sampleDocs(): Doc[] {
  const sessions = SAMPLE_ROWS.map((r): Doc => {
    const spans = r.trace ? sampleDetail(r.id).detail.turns.flatMap((t) => t.spans) : [];
    return {
      kind: "session", id: r.id, at: r.last, subtitle: join([r.agent, r.project, r.branch]), open: { page: "history", session: r.id },
      fields: fields(["Title", 90, r.title], [
        ["Project", 70, r.project], ["Branch", 70, r.branch], ["Folder", 50, r.cwd], ["Agent", 40, r.agent], ["Reply", 50, r.trace?.last_text, LONG],
        ...spans.flatMap((s): [string, number, string][] => [["Step", 55, s.title], ["Step", 55, s.target]]),
        ...(r.trace?.top_files ?? []).map(([f]): [string, number, string] => ["File", 60, f]),
        ...[...new Set(spans.map((s) => s.name))].map((t): [string, number, string] => ["Tool", 55, t]),
      ]),
    };
  });
  const prompts = samplePrompts("", "newest").rows.map((p): Doc => ({
    kind: "prompt", id: p.id, at: p.at, subtitle: join([p.project, p.session]), open: { page: "history", session: p.file },
    fields: fields(["Prompt", 85, p.text], [["Project", 70, p.project], ["Session", 40, p.session]]),
  }));
  const logs = sampleLogs("all", "", "", 30, "count").groups.map((g): Doc => ({
    kind: "log", id: g.key, at: g.last, open: { page: "logs", problem: g.key },
    subtitle: join([{ error: "Error", warn: "Declined", info: "Note" }[g.level], `${g.count} ${g.count === 1 ? "time" : "times"}`, g.projects[0]]),
    fields: fields(["Title", 90, g.title], [
      ["Error", 75, g.why, LONG],
      ...g.recent.flatMap((l): [string, number, string][] => [["Message", 65, l.message], ["Tool", 55, l.tool], ["Command", 60, l.what]]),
      ...g.projects.map((p): [string, number, string] => ["Project", 70, p]),
    ]),
  }));
  return [...sessions, ...prompts, ...sampleLive().agents.map(liveDoc), ...logs];
}

// MARK: the query

const rank = (tier: Tier, weight: number, bonus: number) => tierN(tier) * 100_000 + weight * 1000 + bonus;

function merge(r: Range[]): Range[] {
  const out: Range[] = [];
  for (const x of [...r].sort((a, b) => a[0] - b[0] || a[1] - b[1])) {
    const l = out[out.length - 1];
    if (l && x[0] <= l[1]) l[1] = Math.max(l[1], x[1]); else out.push([x[0], x[1]]);
  }
  return out;
}

interface Found { score: number; tier: Tier; field: number | null; marks: Map<number, Range[]> }

function matchDoc(doc: Doc, words: Text[], phrase: Text | null): Found | null {
  let score = 0, worst = 6, bestField: [number, number] | null = null;
  const marks = new Map<number, Range[]>();
  const add = (i: number, r: Range[]) => marks.set(i, [...(marks.get(i) ?? []), ...r]);
  for (const w of words) {
    let best: [number, number, Match] | null = null;
    doc.fields.forEach((f, i) => {
      const m = matchTerm(f.text, w);
      if (!m || (w.length === 1 && tierN(m.tier) < tierN("word_prefix"))) return;
      if (f.weight < NAMES && tierN(m.tier) > tierN("word_prefix")) m.tier = "word_prefix";
      const r = rank(m.tier, f.weight, m.bonus);
      if (!best || r > best[0]) best = [r, i, m];
    });
    if (!best) return null;
    const [r, i, m] = best as [number, number, Match];
    score += r; worst = Math.min(worst, tierN(m.tier)); add(i, m.ranges);
    if (i > 0 && (!bestField || r > bestField[0])) bestField = [r, i];
  }
  if (phrase) {
    let hit: [number, number, Match] | null = null;
    doc.fields.forEach((f, i) => {
      const m = matchTerm(f.text, phrase);
      if (m && tierN(m.tier) >= tierN("substring")) { const r = rank(m.tier, f.weight, m.bonus); if (!hit || r > hit[0]) hit = [r, i, m]; }
    });
    if (hit) { const [r, i, m] = hit as [number, number, Match]; score += r; add(i, m.ranges); }
  }
  for (const [i, r] of marks) marks.set(i, merge(r));
  return { score, tier: TIERS[worst - 1], field: bestField ? (bestField as [number, number])[1] : null, marks };
}

/** A window of `width` characters around the first range, the ranges moved to match. */
export function excerpt(text: string, ranges: Range[], width: number): [string, Range[]] {
  const chars = Array.from(text), n = chars.length;
  if (n <= width) return [text, ranges];
  const first = ranges[0]?.[0] ?? 0;
  let start = first > width / 3 ? first - Math.floor(width / 4) : 0;
  if (start > 0) { for (let i = start; i < Math.min(first, start + 16); i++) if (chars[i] === " ") { start = i + 1; break; } }
  const end = Math.min(start + width, n), lead = start > 0 ? 1 : 0;
  const s = (start > 0 ? "…" : "") + chars.slice(start, end).join("") + (end < n ? "…" : "");
  return [s, ranges.filter((r) => r[1] > start && r[0] < end).map((r): Range => [Math.max(r[0], start) - start + lead, Math.min(r[1], end) - start + lead])];
}

export function searchDocs(docs: Doc[], q: string, limit = 6): SearchResults {
  const t0 = performance.now();
  const seen = new Set<string>();
  const words = q.split(/\s+/).filter(Boolean).map((w) => new Text(w, 64)).filter((w) => { const k = w.low.join(""); return !seen.has(k) && !!seen.add(k); }).slice(0, 8);
  if (!words.length) return { query: q, total: 0, took_ms: 0, groups: [] };
  const phrase = words.length > 1 ? new Text(q, 200) : null;
  const found = docs.flatMap((d) => { const f = matchDoc(d, words, phrase); return f ? [{ d, f }] : []; });
  found.sort((a, b) => b.f.score - a.f.score || (b.d.at ?? "").localeCompare(a.d.at ?? "") || a.d.id.localeCompare(b.d.id));
  const groups: HitGroup[] = [];
  for (const { d, f } of found) {
    let g = groups.find((x) => x.kind === d.kind);
    if (!g) { g = { kind: d.kind, label: LABELS[d.kind], total: 0, hits: [] }; groups.push(g); }
    g.total++;
    if (g.hits.length >= limit) continue;
    const [title, title_ranges] = excerpt(d.fields[0].text.shown, f.marks.get(0) ?? [], 160);
    const [snippet, snippet_ranges] = f.field !== null ? excerpt(d.fields[f.field].text.shown, f.marks.get(f.field) ?? [], 120) : [null, []];
    g.hits.push({ kind: d.kind, id: d.id, title, title_ranges, subtitle: d.subtitle, field: f.field !== null ? d.fields[f.field].label : null,
      snippet, snippet_ranges, at: d.at, tier: f.tier, score: f.score, open: d.open });
  }
  return { query: q, total: found.length, took_ms: performance.now() - t0, groups };
}

let docs: Doc[] | null = null;
/** The browser stand-in for `traces.search`. */
export const sampleSearch = (query: string, limit = 6) => searchDocs((docs ??= sampleDocs()), query, limit);
