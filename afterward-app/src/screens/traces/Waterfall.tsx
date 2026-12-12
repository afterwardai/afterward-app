// Every prompt, step and helper of one session as a bar on a shared time axis. Pick a bar to read what it asked and what came back.
// Quiet stretches fold away like on the Timeline tab, and time nothing accounts for is hatched.
import { memo, useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { tokens } from "../../format";
import { Ico } from "../../icons";
import { Btn, Seg } from "../../kit";
import { axisOf, ms } from "./axis";
import { clock, copy, dateTime, int, money, msDuration } from "./fmt";
import { Code } from "./parts";
import { Diff, Fold, ICON, pretty } from "./Steps";
import { parentOf, rowsOf, SLOW_MS, startFolded, untracked, type WfRow } from "./bars";
import type { Detail } from "./types";

type Filter = "all" | "failed" | "slow";
const ROW = 32;
const OVER = 12;

export function Waterfall({ d, open }: { d: Detail; open: (stepId: string) => void }) {
  const b = d.detail;
  const [real, setReal] = useState(false);
  const [filter, setFilter] = useState<Filter>("all");
  const [folded, setFolded] = useState(() => startFolded(b));
  const [sel, setSel] = useState<string | null>(null);
  const [shown, setShown] = useState(false);
  const [view, setView] = useState({ top: 0, h: 600 });
  const list = useRef<HTMLDivElement>(null);

  const { rows, slowest } = useMemo(() => rowsOf(b, folded, filter), [b, folded, filter]);
  const axis = useMemo(() => axisOf(b, real, 6), [b, real]);
  const start = useMemo(() => Math.min(...b.turns.map((t) => ms(t.at))), [b]);
  const failures = useMemo(() => b.turns.reduce((n, t) => n + t.spans.filter((s) => s.failed && !s.denied).length, 0), [b]);
  const slow = useMemo(() => b.turns.reduce((n, t) => n + t.spans.filter((s) => s.ms >= SLOW_MS).length, 0), [b]);
  const long = (b.turns.length ? Math.max(...b.turns.map((t) => ms(t.at))) : 0) - start > 86_400_000;
  const gaps = useMemo(() => new Map(b.turns.map((t, i) => [t.id, untracked(b, t, i, axis)] as const)), [b, axis]);
  const at = sel ? rows.findIndex((r) => r.id === sel) : -1;
  const current = at >= 0 ? rows[at] : null;

  // Which rows are on screen: every row is the same height, so it is a division.
  useEffect(() => {
    const el = list.current;
    if (!el) return;
    let raf = 0;
    const read = () => { raf = 0; setView((v) => (v.top === el.scrollTop && v.h === el.clientHeight ? v : { top: el.scrollTop, h: el.clientHeight })); };
    const on = () => { if (!raf) raf = requestAnimationFrame(read); };
    read();
    el.addEventListener("scroll", on, { passive: true });
    const ro = new ResizeObserver(on);
    ro.observe(el);
    return () => { el.removeEventListener("scroll", on); ro.disconnect(); if (raf) cancelAnimationFrame(raf); };
  }, []);

  const reveal = useCallback((i: number) => {
    const el = list.current;
    if (!el) return;
    const top = HEAD + i * ROW, bottom = top + ROW;
    if (top < el.scrollTop + HEAD) el.scrollTop = Math.max(0, top - HEAD);
    else if (bottom > el.scrollTop + el.clientHeight) el.scrollTop = bottom - el.clientHeight;
  }, []);
  const pick = useCallback((id: string, i?: number) => { setSel(id); setShown(true); if (i !== undefined) reveal(i); }, [reveal]);
  const toggle = useCallback((id: string) => setFolded((f) => { const n = new Set(f); if (n.has(id)) n.delete(id); else n.add(id); return n; }), []);

  const onKey = (e: KeyboardEvent) => {
    if (e.target instanceof HTMLElement && e.target.closest("button, input, select, a, pre")) return;
    const go = (i: number) => { const r = rows[Math.max(0, Math.min(rows.length - 1, i))]; if (r) { e.preventDefault(); pick(r.id, rows.indexOf(r)); } };
    if (e.key === "ArrowDown") go(at + 1);
    else if (e.key === "ArrowUp") go(at < 0 ? 0 : at - 1);
    else if (e.key === "Home") go(0);
    else if (e.key === "End") go(rows.length - 1);
    else if (e.key === "ArrowRight" && current) {
      e.preventDefault();
      if (current.kids && !current.open) toggle(current.id);
      else if (rows[at + 1]?.depth > current.depth) go(at + 1);
    } else if (e.key === "ArrowLeft" && current) {
      e.preventDefault();
      if (current.kids && current.open) toggle(current.id);
      else { const p = parentOf(rows, current.id); if (p) pick(p, rows.findIndex((r) => r.id === p)); }
    } else if (e.key === "Enter" || e.key === " ") { if (current) { e.preventDefault(); setShown((s) => !s); } }
    else if (e.key === "Escape" && shown) { e.preventDefault(); e.stopPropagation(); setShown(false); }
  };

  const first = Math.max(0, Math.floor((view.top - HEAD) / ROW) - OVER);
  const last = Math.min(rows.length, Math.ceil((view.top + view.h) / ROW) + OVER);
  const turnsFolded = b.turns.length > 0 && b.turns.every((t) => folded.has(`t${t.id}`));
  const label = (iso: number) => (long ? dateTime : clock)(new Date(iso).toISOString());

  return (
    <div className="wf">
      <div className="wf-tools">
        <Seg<Filter> value={filter} onChange={setFilter} options={[{ id: "all", label: "Everything" }, { id: "failed", label: `Failed ${failures}` }, { id: "slow", label: `Slow ${slow}` }]} />
        <Seg<"folded" | "real"> value={real ? "real" : "folded"} onChange={(v) => setReal(v === "real")} options={[{ id: "folded", label: "Skip idle time" }, { id: "real", label: "Real time" }]} />
        <Btn onClick={() => setFolded(turnsFolded ? new Set() : new Set(b.turns.map((t) => `t${t.id}`)))}>{turnsFolded ? "Open all" : "Fold all"}</Btn>
        <span className="wf-key" aria-hidden="true">
          <i className="k-shell" />Shell <i className="k-read" />Read and search <i className="k-edit" />Edit <i className="k-agent" />Helpers <i className="k-bad" />Failed <i className="hatch" />Nothing recorded
        </span>
      </div>
      <div className="wf-chart" ref={list} role="tree" aria-label="Waterfall" aria-activedescendant={current ? `wf-${current.id}` : undefined} tabIndex={0} onKeyDown={onKey}>
        <div className="wf-head" style={{ height: HEAD }}>
          <span className="wf-corner">Step</span>
          <div className="wf-axis" aria-hidden="true">
            {axis.ticks.map((t, i) => <span key={i} style={{ left: `${t.pos * 100}%` }}>{label(t.time)}</span>)}
          </div>
        </div>
        <div className="wf-body" style={{ height: rows.length * ROW }}>
          <div className="wf-lines" aria-hidden="true">
            {axis.ticks.slice(1, -1).map((t, i) => <i key={i} style={{ left: `${t.pos * 100}%` }} />)}
            {axis.breaks.map((g, i) => <i key={`b${i}`} className="brk" style={{ left: `${g.pos * 100}%` }} title={`${msDuration(g.ms)} idle`} />)}
          </div>
          {rows.slice(first, last).map((r, k) => (
            <Line key={r.id} r={r} y={(first + k) * ROW} on={sel === r.id} slowest={slowest === r.id} axisAt={axis.at}
              holes={r.k === "turn" ? gaps.get(r.turn.id) : undefined} pick={pick} toggle={toggle} index={first + k} />
          ))}
          {rows.length === 0 && <p className="empty wf-empty">Nothing matches. Show everything.</p>}
        </div>
      </div>
      {shown && current
        ? <aside className="wf-panel" aria-label={`${current.label} details`}><Panel r={current} start={start} open={open} close={() => setShown(false)} /></aside>
        : <p className="wf-hint faint">{rows.length ? "Pick a bar to read what it asked and what came back. Arrow keys move, left and right fold." : ""}</p>}
    </div>
  );
}

const HEAD = 28;

const Line = memo(function Line({ r, y, on, slowest, axisAt, holes, pick, toggle, index }: {
  r: WfRow; y: number; on: boolean; slowest: boolean; axisAt: (t: number) => number; holes?: [number, number][];
  pick: (id: string, i?: number) => void; toggle: (id: string) => void; index: number;
}) {
  const left = axisAt(r.from), right = axisAt(r.to);
  const kind = r.k === "step" ? r.span.kind : r.k === "hstep" ? r.step.kind : r.k === "helper" ? "agent" : "turn";
  const icon = r.k === "turn" ? null : r.failed ? "warn" : ICON[kind === "turn" ? "other" : kind];
  const dur = r.k === "turn" ? r.turn.seconds * 1000 : r.to - r.from;
  return (
    <div id={`wf-${r.id}`} role="treeitem" aria-level={r.depth + 1} aria-selected={on} aria-expanded={r.kids ? r.open : undefined}
      aria-label={`${r.label}, ${r.k === "turn" ? "prompt" : kind}, ${r.failed ? "failed" : msDuration(dur)}`}
      className={`wf-row d${r.depth} ${r.k}` + (on ? " on" : "") + (r.failed ? " failed" : "")} style={{ transform: `translateY(${y}px)` }}
      onClick={() => pick(r.id, index)}>
      <div className="wf-name" style={{ paddingLeft: 8 + r.depth * 16 }}>
        {r.kids ? <button className="wf-caret" aria-label={r.open ? "Fold" : "Open"} tabIndex={-1} onClick={(e) => { e.stopPropagation(); toggle(r.id); }}><i className={r.open ? "open" : ""} /></button> : <span className="wf-caret" />}
        {icon && <span className="wf-ic"><Ico name={icon} size={13} still /></span>}
        {r.k === "turn" && <span className="wf-n">{r.index + 1}</span>}
        <span className="wf-text" title={r.label}>{r.label}</span>
        {r.k === "turn" && r.sub && <em className="wf-tag bad">{r.sub}</em>}
        {r.tag && <em className={"wf-tag " + (r.tag === "Slowest" ? "slow" : "bad")}>{r.tag}</em>}
        {slowest && !r.tag && <em className="wf-tag slow">Slowest</em>}
        <span className="wf-dur num">{r.k === "step" && r.span.kind === "ask" ? "" : msDuration(dur)}</span>
      </div>
      <div className="wf-track">
        <i className={`wf-bar k-${r.failed ? "bad" : kind}`} style={{ left: `${left * 100}%`, width: `${Math.max(0, right - left) * 100}%` }} />
        {holes?.map(([a, z], i) => <i key={i} className="wf-hole hatch" style={{ left: `${axisAt(a) * 100}%`, width: `${(axisAt(z) - axisAt(a)) * 100}%` }} title={`${msDuration(z - a)} nothing recorded`} />)}
      </div>
    </div>
  );
});

function Panel({ r, start, open, close }: { r: WfRow; start: number; open: (id: string) => void; close: () => void }) {
  const t = (n: number) => `+${msDuration(n - start)} · ${clock(new Date(n).toISOString())}`;
  const facts: [string, string][] = [];
  let body: ReactNode = null;
  let go: string | null = null;
  if (r.k === "turn") {
    const x = r.turn;
    facts.push(["Started", t(r.from)], ["Ran for", msDuration(r.turn.seconds * 1000)], ["Steps", int(x.spans.length)], ["Cost", money(x.cost)], ["Tokens", `${tokens(x.in_tokens)} in · ${tokens(x.out_tokens)} out`], ["Peak context", tokens(x.peak_context)]);
    body = <>
      <section><h3>You asked</h3><Fold><Code text={x.prompt} /></Fold></section>
      {x.reply && <section><h3>It ended with</h3><Fold end><Code text={x.reply} /></Fold></section>}
    </>;
    go = `t${x.id}`;
  } else if (r.k === "step") {
    const s = r.span;
    facts.push(["Started", t(r.from)], ["Took", s.kind === "ask" ? "waiting on you" : msDuration(s.ms)], ["Result", s.denied ? "You declined" : s.failed ? "Failed" : "Done"]);
    if (s.added || s.removed) facts.push(["Changes", `+${s.added} −${s.removed}`]);
    if (s.target && s.target !== s.title) facts.push(["On", s.target]);
    body = <>
      <section><div className="trs-sec"><h3>{s.kind === "shell" ? "Command" : s.kind === "edit" ? "Change" : "Asked for"}</h3><Btn icon="copy" onClick={() => copy(s.input)}>Copy</Btn></div>
        <Fold>{s.kind === "edit" ? <Diff text={s.input} /> : <Code text={pretty(s.input)} />}</Fold></section>
      <section><div className="trs-sec"><h3>Came back</h3><Btn icon="copy" onClick={() => copy(s.output)}>Copy</Btn></div>
        <Fold end={s.failed}><Code text={pretty(s.output)} bad={s.failed} /></Fold></section>
    </>;
    go = r.step;
  } else if (r.k === "helper") {
    const h = r.helper;
    facts.push(["Started", t(r.from)], ["Ran for", msDuration(r.to - r.from)], ["Model requests", int(h.requests)], ["Tokens", tokens(h.input + h.output + h.cache_read + h.cache_write)], ["Cost", money(h.cost)], ["Steps", int(h.steps.length)]);
    if (h.model) facts.push(["Model", h.model.replace(/^claude-/, "")]);
    body = h.role ? <section><h3>Role</h3><p className="trs-why">{h.role}</p></section> : null;
  } else {
    const s = r.step;
    facts.push(["Started", t(r.from)], ["Took", msDuration(s.ms)], ["Result", s.denied ? "You declined" : s.failed ? "Failed" : "Done"]);
    if (s.target && s.target !== s.title) facts.push(["On", s.target]);
  }
  return (
    <>
      <header className="wf-ph">
        <h2 title={r.label}>{r.label}</h2>
        <span>{go && <Btn onClick={() => open(go)}>Open in Steps</Btn>}<Btn onClick={close}>Close</Btn></span>
      </header>
      <dl className="wf-facts">{facts.map(([k, v]) => <div key={k}><dt>{k}</dt><dd title={v}>{v}</dd></div>)}</dl>
      {body}
    </>
  );
}
