// The whole session on one time axis: your prompts, the model, each kind of tool, and what every request carried.
// Under it, every number the log can answer for.
import { useEffect, useMemo, useState, type MouseEvent, type ReactNode } from "react";
import { tokens } from "../../format";
import { Btn, Seg } from "../../kit";
import { clock, dateTime, dateTimeSec, int, money, msDuration, pct } from "./fmt";
import { stepId } from "./layout";
import { allCalls, axisOf, helperRows, LANES, metrics, ms, toolRows, type Call } from "./axis";
import type { Detail, Helper, Request } from "./types";

type Zoom = "1" | "2" | "4" | "8" | "16";
interface Tip { x: number; y: number; body: ReactNode; flip: boolean }

/** The four kinds of token, in a fixed order with fixed colors. */
const KINDS = [
  { id: "read", label: "Cache read" }, { id: "write", label: "Cache write" }, { id: "input", label: "New input" }, { id: "output", label: "Output" },
] as const;

const place = (from: number, to: number) => ({ left: `${from * 100}%`, width: `${Math.max(0, to - from) * 100}%` });
const model = (m: string) => m.replace(/^claude-/, "");

export function Timeline({ d, open }: { d: Detail; open: (sel: string) => void }) {
  const b = d.detail;
  const [zoom, setZoom] = useState<Zoom>("1");
  const [time, setTime] = useState<"folded" | "real">("folded");
  const [tip, setTip] = useState<Tip | null>(null);
  const [cross, setCross] = useState<number | null>(null);
  const [all, setAll] = useState(false);
  const [allHelpers, setAllHelpers] = useState(false);

  // A tooltip is about what is under the pointer; scrolling moves that away.
  useEffect(() => {
    const hide = () => { setTip(null); setCross(null); };
    window.addEventListener("scroll", hide, true);
    return () => window.removeEventListener("scroll", hide, true);
  }, []);

  const axis = useMemo(() => axisOf(b, time === "real", 6 * Math.min(4, Number(zoom))), [b, time, zoom]);
  const m = useMemo(() => metrics(b), [b]);
  const tools = useMemo(() => toolRows(b), [b]);
  const spans = useMemo(() => allCalls(b), [b]);
  const rowsOfHelpers = useMemo(() => helperRows(b), [b]);
  const own = useMemo(() => b.requests.filter((q) => q.helper === null), [b]);
  const helpers = useMemo(() => [...b.helpers].sort((a, c) => c.cost - a.cost), [b]);
  const who = (i: number | null) => (i === null ? "Main agent" : b.helpers[i].label || "Helper");
  const lanes = LANES.map((l) => ({ ...l, spans: spans.filter((s) => s.kind === l.kind) })).filter((l) => l.spans.length);
  const topSent = Math.max(1, m.peak), topOut = Math.max(1, ...b.requests.map((q) => q.output));
  const spend = useMemo(() => {
    let run = 0;
    return b.requests.map((q) => ({ pos: axis.at(ms(q.at)), run: (run += q.cost) }));
  }, [b, axis]);
  const path = spend.reduce((p, s) => `${p} H${s.pos * 1000} V${100 - (s.run / (m.cost || 1)) * 96}`, "M0 100") + " H1000";

  // Thousands of marks on a long session: draw them once, not on every move of the pointer.
  const marks = useMemo(() => <>
              {axis.breaks.map((g, i) => <i key={i} className="tl-break" style={{ left: `${g.pos * 100}%` }} title={`${msDuration(g.ms)} idle`} />)}
              <div className="tl-axis">{axis.ticks.map((t, i) => <span key={i} style={{ left: `${t.pos * 100}%` }}>{(m.wall > 86_400_000 ? dateTime : clock)(new Date(t.time).toISOString())}</span>)}</div>
              <div className="tl-lane prompts">
                {b.turns.map((t, i) => {
                  const next = b.turns[i + 1];
                  const end = Math.max(...t.spans.map((s) => ms(s.at) + s.ms), ...b.requests.filter((q) => q.turn === i).map((q) => ms(q.at)), ms(t.at));
                  return <button key={t.id} data-turn={i} style={place(axis.at(ms(t.at)), next ? Math.min(axis.at(end), axis.at(ms(next.at))) : axis.at(end))} aria-label={`Prompt ${i + 1}: ${t.prompt.slice(0, 80)}`}><b>{i + 1}</b><span>{t.prompt}</span></button>;
                })}
              </div>
              <div className="tl-lane">{b.requests.map((q, i) => <i key={i} className={"tl-mark model" + (q.helper !== null ? " by-helper" : "")} data-request={i} style={place(axis.at(ms(q.from)), axis.at(ms(q.at)))} />)}</div>
              {lanes.map((l) => (
                <div key={l.kind} className="tl-lane">
                  {l.spans.map((s) => <i key={spans.indexOf(s)} className={"tl-mark" + (s.failed ? " failed" : "") + (s.helper !== null ? " by-helper" : "")} data-call={spans.indexOf(s)} style={place(axis.at(ms(s.at)), axis.at(ms(s.at) + s.ms))} />)}
                </div>
              ))}
              {rowsOfHelpers.map((row, n) => (
                <div key={n} className="tl-lane helpers">
                  {row.map((i) => { const h = b.helpers[i]; return <i key={i} className="tl-mark helper" data-helper={i} style={place(axis.at(ms(h.from)), axis.at(ms(h.to)))}><em>{h.label}</em></i>; })}
                </div>
              ))}
              <div className={"tl-chart tall" + (b.requests.length > 300 ? " dense" : "")} data-chart="own">
                {own.map((q, i) => (
                  <span key={i} className="tl-col" style={{ left: `${axis.at(ms(q.at)) * 100}%`, height: `${((q.input + q.cache_read + q.cache_write) / topSent) * 100}%` }}>
                    <i className="input" style={{ flexGrow: q.input }} /><i className="write" style={{ flexGrow: q.cache_write }} /><i className="read" style={{ flexGrow: q.cache_read }} />
                  </span>
                ))}
                {b.compactions.map((c, i) => <i key={i} className="tl-compact" style={{ left: `${axis.at(ms(c)) * 100}%` }}><em>Summarized</em></i>)}
              </div>
              <div className={"tl-chart" + (b.requests.length > 300 ? " dense" : "")} data-chart>
                {b.requests.map((q, i) => <span key={i} className="tl-col" style={{ left: `${axis.at(ms(q.at)) * 100}%`, height: `${(q.output / topOut) * 100}%` }}><i className="output" style={{ flexGrow: 1 }} /></span>)}
              </div>
              <div className="tl-chart" data-chart>
                <svg viewBox="0 0 1000 100" preserveAspectRatio="none" aria-hidden="true"><path className="area" d={`${path} V100 Z`} /><path className="line" d={path} /></svg>
              </div>
  </>, [b, axis]); // eslint-disable-line react-hooks/exhaustive-deps

  const stepTip = (s: Call) => <>
    <b>{s.title}</b>
    {s.target && s.target !== s.title && <code>{s.target}</code>}
    <span>{clock(s.at)}, took {msDuration(s.ms)}, prompt {s.turn + 1}</span>
    {s.helper !== null && <span>By helper: {who(s.helper)}</span>}
    {s.failed && <span className="bad">{s.denied ? "You declined it" : "Failed"}</span>}
    {(s.added > 0 || s.removed > 0) && <span>+{s.added} −{s.removed} lines</span>}
  </>;
  const requestTip = (q: Request, i: number) => <>
    <b>Request {i + 1} of {b.requests.length}</b>
    {q.helper !== null && <span>By helper: {who(q.helper)}</span>}
    <span>{clock(q.at)}, {model(q.model)}, took {msDuration(ms(q.at) - ms(q.from))}, prompt {q.turn + 1}</span>
    <dl>
      {KINDS.map((k) => <div key={k.id}><dt><i className={k.id} />{k.label}</dt><dd>{int(k.id === "read" ? q.cache_read : k.id === "write" ? q.cache_write : k.id === "input" ? q.input : q.output)}</dd></div>)}
      <div><dt>Cost</dt><dd>{money(q.cost)}</dd></div>
      <div><dt>Tools it asked for</dt><dd>{q.tools}</dd></div>
    </dl>
  </>;

  const helperTip = (h: Helper) => <>
    <b>{h.label || "Helper"}</b>
    <span>{h.role || "helper"}{h.model && `, ${model(h.model)}`}, prompt {h.turn + 1}</span>
    <span>{clock(h.from)}, ran {msDuration(ms(h.to) - ms(h.from))}</span>
    <span>{h.requests} requests, {h.steps.length} tool calls, {h.steps.filter((s) => s.failed).length} failed</span>
    <span>{tokens(h.input + h.output + h.cache_read + h.cache_write)} tokens, {money(h.cost)}</span>
  </>;
  const callAt = (mark: HTMLElement) => spans[Number(mark.dataset.call)];
  /** Where a mark leads in Steps: the call itself, or the one that sent the helper. */
  const stepOf = (turn: number, id: number | null) => {
    const i = b.turns[turn].spans.findIndex((x) => x.id === id);
    return i < 0 ? `t${turn}` : stepId(turn, i);
  };

  /** One handler for the whole chart: a crosshair follows the pointer, and the mark under it is described. */
  const hover = (e: MouseEvent<HTMLDivElement>) => {
    const track = e.currentTarget.getBoundingClientRect();
    const pos = (e.clientX - track.left) / track.width;
    setCross(pos >= 0 && pos <= 1 ? pos : null);
    const el = e.target as HTMLElement;
    const mark = el.closest<HTMLElement>("[data-call],[data-helper],[data-request],[data-turn]");
    let body: ReactNode = null;
    if (mark?.dataset.call) body = stepTip(callAt(mark));
    else if (mark?.dataset.helper) body = helperTip(b.helpers[Number(mark.dataset.helper)]);
    else if (mark?.dataset.request) { const i = Number(mark.dataset.request); body = requestTip(b.requests[i], i); }
    else if (mark?.dataset.turn) { const t = b.turns[Number(mark.dataset.turn)]; body = <><b>Prompt {t.id + 1}</b><span className="clamp">{t.prompt}</span><span>{clock(t.at)}, {msDuration(t.seconds * 1000)}, {t.spans.length} tool calls, {money(t.cost)}</span></>; }
    else if (el.closest("[data-chart]") && b.requests.length) {
      // Charts answer anywhere along their height, with the nearest request. Context is the main agent's alone.
      const among = el.closest("[data-chart=own]") ? own : b.requests;
      if (among.length) {
        const off = (q: Request) => Math.abs(axis.at(ms(q.at)) - pos);
        const best = among.reduce((x, q) => (off(q) < off(x) ? q : x));
        body = requestTip(best, b.requests.indexOf(best));
      }
    }
    setTip(body ? { x: e.clientX, y: e.clientY, body, flip: e.clientX > window.innerWidth - 340 } : null);
  };
  const click = (e: MouseEvent) => {
    const mark = (e.target as HTMLElement).closest<HTMLElement>("[data-call],[data-helper],[data-turn]");
    if (mark?.dataset.call) { const s = callAt(mark); open(stepOf(s.turn, s.span ? s.span.id : b.helpers[s.helper!].span)); }
    else if (mark?.dataset.helper) { const h = b.helpers[Number(mark.dataset.helper)]; open(stepOf(h.turn, h.span)); }
    else if (mark?.dataset.turn) open(`t${mark.dataset.turn}`);
  };

  const rows = useMemo(() => {
    const requests = all ? b.requests : b.requests.slice(0, 50);
    return (
          <tbody>{requests.map((q, i) => (
            <tr key={i}><td className="right">{i + 1}</td><td>{dateTimeSec(q.at)}</td><td className="tl-label" title={who(q.helper)}>{who(q.helper)}</td><td className="right">{q.turn + 1}</td><td>{model(q.model)}</td>
              <td className="right">{int(q.input)}</td><td className="right">{int(q.cache_write)}</td><td className="right">{int(q.cache_read)}</td><td className="right">{pct(q.cache_read / Math.max(1, q.input + q.cache_read + q.cache_write))}</td>
              <td className="right">{int(q.output)}</td><td className="right">{q.tools}</td><td className="right">{msDuration(ms(q.at) - ms(q.from))}</td><td className="right">{money(q.cost)}</td></tr>))}</tbody>
    );
  }, [b, all]);

  return (
    <div className="tl">
      <dl className="tl-head">
        {[["Start to end", msDuration(m.wall), `${msDuration(m.working)} working`], ["Tool calls", int(m.calls), `${m.failed ? `${m.failed} failed` : "none failed"}${m.helperCalls ? `, ${int(m.helperCalls)} by helpers` : ""}`],
          ["Model requests", int(m.requests), `${b.turns.length} prompt${b.turns.length === 1 ? "" : "s"}`], ["Tokens", tokens(m.tokens), `${tokens(m.output)} written`],
          ["Cache hit rate", pct(m.hit), `${tokens(m.read)} read back`], ["Cost", money(m.cost), m.helperCost > 0 ? `${money(m.helperCost)} by helpers` : `${money(m.saved)} saved by cache`]]
          .map(([k, v, n]) => <div key={k}><dt>{k}</dt><dd>{v}</dd><small>{n}</small></div>)}
      </dl>

      <section className="tl-card" aria-label="Timeline of the session">
        <div className="tl-tools">
          <h3>Timeline</h3>
          <span className="tl-legend">{KINDS.slice(0, 3).map((k) => <span key={k.id}><i className={k.id} />{k.label}</span>)}<span><i className="failed" />Failed</span>{b.helpers.length > 0 && <span><i className="helper" />Helper's work</span>}</span>
          <Seg<"folded" | "real"> value={time} onChange={setTime} options={[{ id: "folded", label: "Skip idle time" }, { id: "real", label: "Real time" }]} />
          <Seg<Zoom> value={zoom} onChange={setZoom} options={(["1", "2", "4", "8", "16"] as Zoom[]).map((z) => ({ id: z, label: z === "1" ? "Fit" : `${z}×` }))} />
        </div>
        <div className="tl-body">
          <div className="tl-names" aria-hidden="true">
            <span className="axis" /><span>Prompts</span><span>Model</span>
            {lanes.map((l) => <span key={l.kind}>{l.label}<em>{l.spans.length}</em></span>)}
            {rowsOfHelpers.map((_, n) => <span key={n}>{n === 0 && <>Helpers<em>{b.helpers.length}</em></>}</span>)}
            <span className="chart tall">Context sent<em>up to {tokens(m.peak)}</em></span>
            <span className="chart">Output<em>up to {tokens(topOut)}</em></span>
            <span className="chart">Spend<em>{money(m.cost)}</em></span>
          </div>
          <div className="tl-scroll">
            <div className={"tl-track" + (b.requests.length > 300 ? " dense" : "")} style={{ width: `${Number(zoom) * 100}%` }} onMouseMove={hover} onMouseLeave={() => { setTip(null); setCross(null); }} onClick={click}>
              {marks}
              {cross !== null && <i className="tl-cross" style={{ left: `${cross * 100}%` }} />}
            </div>
          </div>
        </div>
        <p className="tl-note">Click a prompt or a tool call to open it in Steps. Hover for details.{m.helpers > 0 && " Faded marks are work done by helpers. Context is the main agent's only."}</p>
      </section>
      {tip && <div className={"tl-tip" + (tip.flip ? " flip" : "")} style={{ left: tip.x, top: Math.min(tip.y, window.innerHeight - 240) }} role="tooltip">{tip.body}</div>}

      <section className="tl-card">
        <h3>Where the tokens and money went</h3>
        {[{ label: "Tokens", parts: [m.read, m.write, m.input, m.output], show: tokens, whole: m.tokens },
          { label: "Cost", parts: [m.costRead, m.costWrite, m.costInput, m.costOutput], show: money, whole: m.cost }].map((row) => (
          <div key={row.label} className="tl-split">
            <span>{row.label}</span>
            <div className="tl-stack">{row.parts.map((v, i) => v > 0 && <i key={i} className={KINDS[i].id} style={{ flexGrow: v }} title={`${KINDS[i].label}: ${row.show(v)}`} />)}</div>
            <ul>{row.parts.map((v, i) => <li key={i}><i className={KINDS[i].id} />{KINDS[i].label}<b>{row.show(v)}</b><small>{pct(row.whole > 0 ? v / row.whole : 0)}</small></li>)}</ul>
          </div>
        ))}
      </section>

      <section className="tl-ledger">
        {([
          ["Time", [["Start to end", msDuration(m.wall)], ["Agent working", msDuration(m.working)], ["Model answering", msDuration(m.model)], ["Tools running", msDuration(m.tools)], ["Waiting on you", msDuration(d.facts.wait_seconds * 1000)], ["Questions open", msDuration(m.asking)]]],
          ["Calls", [["Tool calls", int(m.calls)], ["Failed", int(m.failed)], ["You declined", int(m.denied)], ["By helpers", int(m.helperCalls)], ["Requests with several tools", int(m.parallel)], ["Tool calls per prompt", (m.calls / Math.max(1, b.turns.length)).toFixed(1)]]],
          ["Context", [["Largest request", tokens(m.peak)], ["Typical request", tokens(m.typical)], ["First request", tokens(m.first)], ["Times summarized", int(b.compactions.length)], ["Cache hit rate", pct(m.hit)], ["Read back per token cached", m.write > 0 ? `${(m.read / m.write).toFixed(1)}×` : "–"]]],
          ["Money", [["Total at list prices", money(m.cost)], ["Per request", money(m.cost / Math.max(1, m.requests))], ["Per prompt", money(m.cost / Math.max(1, b.turns.length))], ["Per working hour", money(m.working > 0 ? m.cost / (m.working / 3_600_000) : 0)], ["Saved by cache", money(m.saved)], ["Against your usual", d.usual_cost > 0 ? `${(d.cost / d.usual_cost).toFixed(1)}×` : "–"]]],
          ["Output", [["Files changed", int(b.files.length)], ["Lines added", int(m.added)], ["Lines removed", int(m.removed)], ["Tokens written", tokens(m.output)], ["Written per request", tokens(m.output / Math.max(1, m.requests))], ["Cost per changed line", m.added + m.removed > 0 ? money(m.cost / (m.added + m.removed)) : "–"]]],
        ] as [string, [string, string][]][]).map(([name, rows]) => (
          <div key={name}><h3>{name}</h3><dl>{rows.map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl></div>
        ))}
      </section>

      {b.helpers.length > 0 && (
        <section className="tl-card">
          <h3>Helper agents</h3>
          <p className="tl-note">{int(m.helpers)} sent, {int(m.helperRequests)} requests, {tokens(m.helperTokens)} tokens, {money(m.helperCost)} ({pct(m.cost > 0 ? m.helperCost / m.cost : 0)} of the session).</p>
          <div className="tbl-wrap"><table className="tbl">
            <thead><tr><th>Helper</th><th>Type</th><th>Model</th><th className="right">Prompt</th><th className="right">Ran</th><th className="right">Requests</th><th className="right">Tool calls</th><th className="right">Failed</th><th className="right">Tokens</th><th className="right">Cost</th></tr></thead>
            <tbody>{(allHelpers ? helpers : helpers.slice(0, 15)).map((h, i) => {
              const failed = h.steps.filter((s) => s.failed).length;
              return (
                <tr key={i}><td className="tl-label" title={h.label}><button onClick={() => open(stepOf(h.turn, h.span))}>{h.label || "Helper"}</button></td><td>{h.role || "–"}</td><td>{h.model ? model(h.model) : "–"}</td><td className="right">{h.turn + 1}</td>
                  <td className="right">{msDuration(ms(h.to) - ms(h.from))}</td><td className="right">{int(h.requests)}</td><td className="right">{int(h.steps.length)}</td><td className={"right" + (failed ? " bad" : "")}>{failed}</td>
                  <td className="right">{tokens(h.input + h.output + h.cache_read + h.cache_write)}</td><td className="right">{money(h.cost)}</td></tr>
              );
            })}</tbody>
          </table></div>
          {helpers.length > 15 && <div><Btn onClick={() => setAllHelpers(!allHelpers)}>{allHelpers ? "Show the costliest 15" : `Show all ${int(helpers.length)}`}</Btn></div>}
        </section>
      )}

      <section className="tl-card">
        <h3>Tools</h3>
        <div className="tbl-wrap"><table className="tbl">
          <thead><tr><th>Tool</th><th className="right">Calls</th><th className="right">Failed</th><th className="right">Declined</th><th className="right">Total time</th><th className="right">Average</th><th className="right">Slowest</th></tr></thead>
          <tbody>{tools.map((t) => (
            <tr key={t.name}><td className="mono">{t.name}</td><td className="right">{int(t.calls)}</td><td className={"right" + (t.failed ? " bad" : "")}>{int(t.failed)}</td><td className="right">{int(t.denied)}</td>
              <td className="right">{msDuration(t.time)}</td><td className="right">{msDuration(t.time / t.calls)}</td><td className="right">{msDuration(t.slowest)}</td></tr>))}</tbody>
        </table></div>
      </section>

      <section className="tl-card">
        <h3>Every model request</h3>
        <div className="tbl-wrap"><table className="tbl">
          <thead><tr><th className="right">#</th><th>When</th><th>Who</th><th className="right">Prompt</th><th>Model</th><th className="right">New input</th><th className="right">Cache write</th><th className="right">Cache read</th><th className="right">Hit rate</th><th className="right">Output</th><th className="right">Tools</th><th className="right">Took</th><th className="right">Cost</th></tr></thead>
          {rows}
        </table></div>
        {b.requests.length > 50 && <div><Btn onClick={() => setAll(!all)}>{all ? "Show the first 50" : `Show all ${int(b.requests.length)}`}</Btn></div>}
      </section>
    </div>
  );
}
