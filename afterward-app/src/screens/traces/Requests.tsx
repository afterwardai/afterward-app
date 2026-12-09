// Every call to a model, one row each: filter it, sort it, add it up, and open the prompt it belonged to.
import { useMemo, useState } from "react";
import { ToolLogo } from "../../brand";
import { Btn, Seg } from "../../kit";
import { agentId } from "../../links";
import { dateTimeSec, int, money, msDuration, pct } from "./fmt";
import { ms } from "./axis";
import type { DetailBody, Request } from "./types";

type Who = "all" | "main" | "helpers";
type Key = "at" | "input" | "write" | "read" | "hit" | "output" | "tools" | "took" | "cost";
const STEP = 50;
const SLOW_HIT = 0.7;

const seconds = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit", second: "2-digit" });
const model = (m: string) => m.replace(/^claude-/, "");
const hit = (q: Request) => q.cache_read / Math.max(1, q.input + q.cache_read + q.cache_write);
const took = (q: Request) => ms(q.at) - ms(q.from);
const VALUE: Record<Key, (q: Request) => number> = {
  at: (q) => ms(q.at), input: (q) => q.input, write: (q) => q.cache_write, read: (q) => q.cache_read, hit, output: (q) => q.output, tools: (q) => q.tools, took, cost: (q) => q.cost,
};
const COLUMNS: { key: Key; label: string }[] = [
  { key: "input", label: "New input" }, { key: "write", label: "Cache write" }, { key: "read", label: "Cache read" }, { key: "hit", label: "Hit rate" },
  { key: "output", label: "Output" }, { key: "tools", label: "Tools" }, { key: "took", label: "Took" }, { key: "cost", label: "Cost" },
];

export function Requests({ b, agent, open }: { b: DetailBody; agent: string; open: (sel: string) => void }) {
  const logo = agentId(agent);
  const [who, setWho] = useState<Who>("all");
  const [sort, setSort] = useState<{ key: Key; down: boolean }>({ key: "at", down: false });
  const [shown, setShown] = useState(STEP);
  const label = (q: Request) => (q.helper === null ? "Main agent" : b.helpers[q.helper].label || "Helper");
  const days = b.requests.length > 1 && new Date(b.requests[0].at).toDateString() !== new Date(b.requests[b.requests.length - 1].at).toDateString();

  const rows = useMemo(() => {
    const list = b.requests.map((q, i) => ({ q, n: i + 1 })).filter(({ q }) => who === "all" || (who === "main") === (q.helper === null));
    const value = VALUE[sort.key];
    return [...list].sort((x, y) => (value(x.q) - value(y.q)) * (sort.down ? -1 : 1) || x.n - y.n);
  }, [b, who, sort]);
  const sum = useMemo(() => rows.reduce((t, { q }) => ({ input: t.input + q.input, write: t.write + q.cache_write, read: t.read + q.cache_read, output: t.output + q.output, tools: t.tools + q.tools, took: t.took + took(q), cost: t.cost + q.cost }),
    { input: 0, write: 0, read: 0, output: 0, tools: 0, took: 0, cost: 0 }), [rows]);
  const costliest = Math.max(1e-9, ...rows.map(({ q }) => q.cost));
  const total = sum.input + sum.write + sum.read;
  const pick = (key: Key) => { setSort((s) => (s.key === key ? { key, down: !s.down } : { key, down: key !== "at" })); setShown(STEP); };
  const head = (key: Key, text: string, right?: boolean) => (
    <th className={right ? "right" : ""} aria-sort={sort.key === key ? (sort.down ? "descending" : "ascending") : "none"}>
      <button onClick={() => pick(key)} title={`Sort by ${text.toLowerCase()}`}>{text}{sort.key === key && <span aria-hidden="true">{sort.down ? " ▾" : " ▴"}</span>}</button>
    </th>
  );

  return (
    <section className="tl-card">
      <div className="tl-tools">
        <h3>Every model request</h3>
        <span className="faint">{who === "all" ? `${int(rows.length)} requests` : `${int(rows.length)} of ${int(b.requests.length)}`}</span>
        {b.helpers.length > 0 && <Seg<Who> value={who} onChange={(v) => { setWho(v); setShown(STEP); }} options={[{ id: "all", label: "All" }, { id: "main", label: "Main agent" }, { id: "helpers", label: "Helpers" }]} />}
      </div>
      <div className="tbl-wrap tl-req"><table className="tbl">
        <thead><tr>
          <th className="right">#</th>{head("at", "When")}<th>Who</th><th className="right">Prompt</th>
          {COLUMNS.map((c) => head(c.key, c.label, true))}
        </tr></thead>
        <tbody>{rows.slice(0, shown).map(({ q, n }) => {
          const h = hit(q), at = new Date(q.at);
          return (
            <tr key={n} className="click" tabIndex={0} title={`Open prompt ${q.turn + 1} in Steps`} onClick={() => open(`t${q.turn}`)} onKeyDown={(e) => { if (e.key === "Enter") open(`t${q.turn}`); }}>
              <td className="right faint">{n}</td>
              <td>{days ? dateTimeSec(q.at) : seconds.format(at)}</td>
              <td className="tl-label" title={label(q)}>
                <span className="tl-who">{logo && <ToolLogo id={logo} name={agent} size={18} />}<span><b>{label(q)}</b><small className="faint">{q.helper === null ? "" : "Helper, "}{model(q.model)}</small></span></span>
              </td>
              <td className="right">{q.turn + 1}</td>
              <td className="right">{int(q.input)}</td><td className="right">{int(q.cache_write)}</td><td className="right">{int(q.cache_read)}</td>
              <td className={"right" + (h < SLOW_HIT ? " warn" : "")}>{pct(h)}</td>
              <td className="right">{int(q.output)}</td><td className="right">{q.tools}</td><td className="right">{msDuration(took(q))}</td>
              <td className="tl-cost"><i style={{ width: `${Math.max(2, (q.cost / costliest) * 100)}%` }} /><span>{money(q.cost)}</span></td>
            </tr>
          );
        })}</tbody>
        <tfoot><tr>
          <td /><td colSpan={3}>{who === "all" ? "Whole session" : who === "main" ? "Main agent" : "Helpers"}</td>
          <td className="right">{int(sum.input)}</td><td className="right">{int(sum.write)}</td><td className="right">{int(sum.read)}</td>
          <td className="right">{total ? pct(sum.read / total) : "–"}</td><td className="right">{int(sum.output)}</td><td className="right">{int(sum.tools)}</td><td className="right">{msDuration(sum.took)}</td><td className="right">{money(sum.cost)}</td>
        </tr></tfoot>
      </table></div>
      {rows.length > shown && (
        <div className="tl-more">
          <Btn onClick={() => setShown(shown + STEP)}>Show {Math.min(STEP, rows.length - shown)} more</Btn>
          <Btn onClick={() => setShown(rows.length)}>Show all {int(rows.length)}</Btn>
        </div>
      )}
    </section>
  );
}
