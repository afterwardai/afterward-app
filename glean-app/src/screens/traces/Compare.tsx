// Two sessions face to face: what each cost and did, how the spend built up, which tools they leaned on and what you asked.
import { useMemo, useState, type MouseEvent } from "react";
import { Loading } from "../../brand";
import { tokens } from "../../format";
import { useLoad } from "../../kit";
import { tr } from "./api";
import { metrics, ms, toolRows } from "./axis";
import { dateTime, duration, int, money, msDuration, pct } from "./fmt";
import { Modal, Sel } from "./parts";
import { sampleDetail } from "./sample";
import type { Detail, SessionRow } from "./types";

const name = (s: SessionRow) => (s.title || s.project).replace(/^Background \([^)]*\):\s*/, "");

/** `lower` says a smaller number is the better one; unmarked rows are just different. */
interface Line { label: string; a: number; b: number; show: (v: number) => string; lower?: boolean }

/** How this session differs from the other, in the shortest honest words. */
function delta(a: number, b: number): string {
  if (a === b) return "same";
  if (b === 0 || a === 0) return a > b ? "more" : "none";
  const r = a / b;
  if (r >= 2) return `${r.toFixed(1)}× more`;
  if (r <= 0.5) return `${(1 / r).toFixed(1)}× less`;
  const p = Math.round((r - 1) * 100);
  return p === 0 ? "about the same" : `${Math.abs(p)}% ${p > 0 ? "more" : "less"}`;
}

/** Spend as it built up, against time spent working (quiet stretches count as at most 30 seconds). */
function spend(d: Detail): [number, number][] {
  let t = 0, cost = 0, last = 0;
  const out: [number, number][] = [[0, 0]];
  for (const q of d.detail.requests) {
    const at = ms(q.at);
    if (last) t += Math.min(30_000, Math.max(0, at - last));
    last = at;
    cost += q.cost;
    out.push([t, cost]);
  }
  return out;
}

function Spend({ a, b }: { a: Detail; b: Detail }) {
  const [x, setX] = useState<number | null>(null);
  const lines = useMemo(() => [spend(a), spend(b)], [a, b]);
  const long = Math.max(1, ...lines.map((l) => l[l.length - 1][0]));
  const top = Math.max(1e-6, ...lines.map((l) => l[l.length - 1][1]));
  const path = (l: [number, number][]) => l.map(([t, c], i) => `${i ? "L" : "M"}${(t / long) * 1000} ${100 - (c / top) * 96}`).join(" ");
  const at = (l: [number, number][], t: number) => [...l].reverse().find((p) => p[0] <= t)?.[1] ?? 0;
  const move = (e: MouseEvent<HTMLDivElement>) => { const r = e.currentTarget.getBoundingClientRect(); setX(Math.max(0, Math.min(1, (e.clientX - r.left) / r.width))); };
  return (
    <section>
      <h3>How the spend built up</h3>
      <div className="cx-plot" onMouseMove={move} onMouseLeave={() => setX(null)}>
        <svg viewBox="0 0 1000 100" preserveAspectRatio="none" role="img" aria-label={`This session reached ${money(lines[0][lines[0].length - 1][1])}, the other ${money(lines[1][lines[1].length - 1][1])}`}>
          <path className="b" d={path(lines[1])} /><path className="a" d={path(lines[0])} />
        </svg>
        {x !== null && <>
          <i className="cx-cross" style={{ left: `${x * 100}%` }} />
          <div className={"cx-read" + (x > 0.6 ? " flip" : "")} style={{ left: `${x * 100}%` }}>
            <span>{msDuration(x * long)} in</span>
            <b><i className="a" />{x * long > lines[0][lines[0].length - 1][0] ? "ended" : money(at(lines[0], x * long))}</b>
            <b><i className="b" />{x * long > lines[1][lines[1].length - 1][0] ? "ended" : money(at(lines[1], x * long))}</b>
          </div>
        </>}
      </div>
      <div className="cx-axis"><span>Start</span><span>{msDuration(long)} of work</span></div>
    </section>
  );
}

function Rows({ title, lines }: { title: string; lines: Line[] }) {
  return (
    <section>
      <h3>{title}</h3>
      {lines.map((l) => {
        const top = Math.max(l.a, l.b, 1e-9);
        const tone = l.lower === undefined || l.a === l.b ? "" : (l.a < l.b) === l.lower ? " ok" : " warn";
        return (
          <div className="cx-row" key={l.label}>
            <span className="cx-label">{l.label}</span>
            <b>{l.show(l.a)}</b>
            <span className="cx-bars" aria-hidden="true"><i className="a" style={{ width: `${(l.a / top) * 100}%` }} /><i className="b" style={{ width: `${(l.b / top) * 100}%` }} /></span>
            <b>{l.show(l.b)}</b>
            <span className={"cx-delta" + tone}>{delta(l.a, l.b)}</span>
          </div>
        );
      })}
    </section>
  );
}

function Body({ a, b }: { a: Detail; b: Detail }) {
  const [x, y] = useMemo(() => [metrics(a.detail), metrics(b.detail)], [a, b]);
  const tools = useMemo(() => {
    const [p, q] = [toolRows(a.detail), toolRows(b.detail)];
    return [...new Set([...p, ...q].map((t) => t.name))]
      .map((n) => ({ name: n, a: p.find((t) => t.name === n)?.calls ?? 0, b: q.find((t) => t.name === n)?.calls ?? 0 }))
      .sort((m, n) => n.a + n.b - (m.a + m.b)).slice(0, 8);
  }, [a, b]);
  const most = Math.max(1, ...tools.map((t) => Math.max(t.a, t.b)));
  const line = (label: string, pick: (m: typeof x) => number, show: (v: number) => string, lower?: boolean): Line => ({ label, a: pick(x), b: pick(y), show, lower });
  const time = (v: number) => msDuration(v);
  return (
    <>
      <p className="cx-verdict">
        Against the other, this session's cost is <b>{delta(x.cost, y.cost)}</b> and its working time is <b>{delta(x.working, y.working)}</b>.
        {" "}It changed {int(a.detail.files.length)} file{a.detail.files.length === 1 ? "" : "s"}; the other changed {int(b.detail.files.length)}.
      </p>
      <Rows title="Cost and time" lines={[
        line("Cost", (m) => m.cost, money, true), line("Of which helpers", (m) => m.helperCost, money),
        line("Agent working", (m) => m.working, time, true), line("Start to end", (m) => m.wall, time),
      ]} />
      <Spend a={a} b={b} />
      <Rows title="What it took" lines={[
        { label: "Prompts from you", a: a.detail.turns.length, b: b.detail.turns.length, show: int, lower: true },
        line("Model requests", (m) => m.requests, int, true), line("Tool calls", (m) => m.calls, int), line("Failed", (m) => m.failed, int, true),
        { label: "Files changed", a: a.detail.files.length, b: b.detail.files.length, show: int },
        line("Lines added", (m) => m.added, int), line("Lines removed", (m) => m.removed, int),
      ]} />
      <Rows title="Tokens and context" lines={[
        line("All tokens", (m) => m.tokens, tokens, true), line("Written by the model", (m) => m.output, tokens),
        line("Cache hit rate", (m) => m.hit, pct, false), line("Largest request", (m) => m.peak, tokens, true),
      ]} />
      <section>
        <h3>Tools they leaned on</h3>
        {tools.map((t) => (
          <div className="cx-tool" key={t.name}>
            <span className="cx-side left"><b>{t.a || ""}</b><i className="a" style={{ width: `${(t.a / most) * 100}%` }} /></span>
            <span className="cx-name" title={t.name}>{t.name}</span>
            <span className="cx-side"><i className="b" style={{ width: `${(t.b / most) * 100}%` }} /><b>{t.b || ""}</b></span>
          </div>
        ))}
      </section>
      <section>
        <h3>What you asked</h3>
        <div className="cx-asks">
          {[a, b].map((d, side) => (
            <ol key={side}>{d.detail.turns.map((t) => (
              <li key={t.id}><i className={side ? "b" : "a"}>{t.id + 1}</i><div><p>{t.prompt}</p><small>{money(t.cost)}, {int(t.spans.length)} tool calls, {duration(t.seconds)}</small></div></li>
            ))}</ol>
          ))}
        </div>
      </section>
    </>
  );
}

export function CompareModal({ row, others, onClose }: { row: SessionRow; others: SessionRow[]; onClose: () => void }) {
  const list = useMemo(() => others.filter((o) => o.id !== row.id && o.cost > 0).sort((a, b) => Number(b.project === row.project) - Number(a.project === row.project)).slice(0, 25), [others, row]);
  const [pick, setPick] = useState(list[0]?.id ?? "");
  const other = list.find((o) => o.id === pick);
  const load = (file: string) => (file ? tr<Detail>("detail", { file }, () => sampleDetail(file)) : Promise.resolve({ data: null as unknown as Detail, sample: false }));
  const first = useLoad(() => load(row.id), [row.id]);
  const second = useLoad(() => load(pick), [pick]);
  // While the next pick loads, the last one must not pose as it.
  const a = first.data, b = second.data?.file === pick ? second.data : null;
  
  return (
    <Modal title="Compare sessions" onClose={onClose} wide>
      {!other ? <p className="dim">There is no other session to compare with yet.</p> : (
        <div className="cx">
          <div className="cx-heads">
            <div><span className="cx-key"><i className="a" />This session</span><b title={row.title}>{name(row)}</b><small>{row.agent} in {row.project}, {dateTime(row.last)}, {row.outcome.label.toLowerCase()}</small></div>
            <div><span className="cx-key"><i className="b" />Compared with</span>
              <Sel label="Compare with" value={pick} onChange={setPick} options={list.map((o) => ({ id: o.id, label: `${name(o).slice(0, 60)} (${money(o.cost)})` }))} />
              <small>{other.agent} in {other.project}, {dateTime(other.last)}, {other.outcome.label.toLowerCase()}</small></div>
          </div>
          {first.error || second.error ? <p className="bad">{first.error || second.error}</p>
            : !a || !b ? <Loading compact label="Reading both sessions…" />
            : a.readable && b.readable ? <Body a={a} b={b} />
            : <>
              <Rows title="Cost and size" lines={[{ label: "Cost", a: row.cost, b: other.cost, show: money, lower: true }, { label: "All tokens", a: row.tokens, b: other.tokens, show: tokens, lower: true }]} />
              <p className="faint">Steps, tools and prompts can be compared when both are Claude Code or OpenCode sessions.</p>
            </>}
        </div>
      )}
    </Modal>
  );
}
