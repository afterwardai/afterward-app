// The trace: on the left what the agent did, in its own words and in order; on the right whatever is picked.
// Nothing picked shows the session as a whole, so the page answers something before the first click.
import { memo, useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { bytes, tokens } from "../../format";
import { Ico, type IconName } from "../../icons";
import { Btn, Seg } from "../../kit";
import { Markdown } from "../../Markdown";
import { clock, copy, duration, int, money, msDuration, pct } from "./fmt";
import { Code, JsonTree, Meter } from "./parts";
import { allSteps, errorLine, failureGroups, groupLabel, repeats, rowsOf, SLOW_MS, stepId, timeByKey, timing, type Filter, type Row } from "./layout";
import type { Detail, Helper, Span, Turn } from "./types";

export const ICON: Record<Span["kind"], IconName> = { shell: "terminal", read: "doc", search: "search", edit: "edit", web: "web", agent: "agents", mcp: "server", plan: "plan", ask: "ask", other: "tools" };

interface Props { d: Detail; sel: string; setSel: (s: string) => void; filter: Filter; setFilter: (f: Filter) => void }

export function Steps({ d, sel, setSel, filter, setFilter }: Props) {
  const b = d.detail;
  const [find, setFind] = useState("");
  const [folded, setFolded] = useState<Set<number>>(new Set());
  const [opened, setOpened] = useState<Set<string>>(new Set());
  const rows = useMemo(() => rowsOf(b, { filter, find, folded, opened }), [b, filter, find, folded, opened]);
  const list = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const base = () => box.current?.offsetTop ?? 0;
  const heights = useMemo(() => rows.map(rowHeight), [rows]);
  const offsets = useMemo(() => { const o = new Float64Array(rows.length + 1); for (let i = 0; i < rows.length; i++) o[i + 1] = o[i] + heights[i]; return o; }, [rows, heights]);
  const owner = useMemo(() => { let t = 0; return rows.map((r, i) => (r.k === "turn" ? (t = i) : t)); }, [rows]);
  const [view, setView] = useState({ top: 0, h: 800 });
  useEffect(() => {
    const el = list.current; if (!el) return;
    let raf = 0;
    const read = () => { raf = 0; setView((v) => (v.top === el.scrollTop && v.h === el.clientHeight ? v : { top: el.scrollTop, h: el.clientHeight })); };
    const soon = () => { if (!raf) raf = requestAnimationFrame(read); };
    el.addEventListener("scroll", soon, { passive: true });
    const ro = new ResizeObserver(soon); ro.observe(el); read();
    return () => { el.removeEventListener("scroll", soon); ro.disconnect(); if (raf) cancelAnimationFrame(raf); };
  }, []);
  const flip = <T,>(set: Set<T>, v: T) => { const n = new Set(set); n.has(v) ? n.delete(v) : n.add(v); return n; };
  const narrowed = filter !== "all" || !!find;
  // Stable, so a row only draws again when its own state changes, not on every pick.
  const toggleTurn = useCallback((t: number) => setFolded((f) => flip(f, t)), []);
  const toggleGroup = useCallback((id: string) => setOpened((o) => flip(o, id)), []);

  const pickable = rows.filter((r) => r.k !== "say");
  const failures = useMemo(() => allSteps(b).filter((x) => x.span.failed), [b]);
  const changes = useMemo(() => allSteps(b).filter((x) => x.span.kind === "edit").length, [b]);
  const slow = useMemo(() => allSteps(b).filter((x) => x.span.ms >= SLOW_MS).length, [b]);

  /** Pick a step from anywhere, opening whatever hides it. */
  const jump = useCallback((id: string) => {
    const m = /^t(\d+)(?:s(\d+))?$/.exec(id);
    if (m) {
      const turn = b.turns[+m[1]];
      setFolded((f) => { if (!f.has(turn.id)) return f; const n = new Set(f); n.delete(turn.id); return n; });
      if (m[2] !== undefined) {
        const all = rowsOf(b, { filter: "all", find: "", folded: new Set(), opened: new Set() });
        const group = all.find((r) => r.k === "group" && r.spans.includes(turn.spans[+m[2]]));
        if (group) setOpened((o) => (o.has(group.id) ? o : new Set(o).add(group.id)));
      }
    }
    setSel(id);
  }, [b, setSel]);
  // Arriving with something already picked (from the timeline), show it in the list.
  useEffect(() => { jump(sel); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  // Only the rows near the viewport exist in the page, so "scroll to it" is arithmetic, not a lookup.
  useEffect(() => {
    const el = list.current, i = rows.findIndex((r) => r.id === sel);
    if (!el || i < 0) return;
    const top = base() + offsets[i], bottom = top + heights[i];
    if (top < el.scrollTop + STICKY) el.scrollTop = Math.max(0, top - STICKY);
    else if (bottom > el.scrollTop + el.clientHeight) el.scrollTop = bottom - el.clientHeight + 8;
  }, [sel, rows.length]); // eslint-disable-line react-hooks/exhaustive-deps

  const nextFailure = () => {
    const order = allSteps(b).map((x) => x.id);
    const from = order.indexOf(sel);
    const next = failures.find((x) => order.indexOf(x.id) > from) ?? failures[0];
    if (next) jump(next.id);
  };
  const onKey = (e: KeyboardEvent) => {
    const i = pickable.findIndex((r) => r.id === sel), r = pickable[i];
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const n = pickable[Math.max(0, Math.min(pickable.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)))];
      if (n) setSel(n.id);
    } else if (r && (e.key === "ArrowLeft" || e.key === "ArrowRight")) {
      e.preventDefault();
      const close = e.key === "ArrowLeft";
      if (r.k === "turn") setFolded((f) => (f.has(r.turn.id) === close ? f : flip(f, r.turn.id)));
      else if (r.k === "group") setOpened((o) => (o.has(r.id) === !close ? o : flip(o, r.id)));
      else if (close) setSel(`t${r.turn.id}`);
    }
  };

  const options = [
    { id: "all" as Filter, label: "Everything" },
    { id: "failed" as Filter, label: `Failed ${failures.length}` },
    { id: "changes" as Filter, label: `Changes ${changes}` },
    { id: "slow" as Filter, label: `Slow ${slow}` },
  ];

  return (
    <div className="trs">
      <SessionMap d={d} sel={sel} onPick={(t) => jump(`t${t}`)} />
      <div className="trs-tools">
        <Seg<Filter> value={filter} onChange={setFilter} options={options} />
        <input className="trs-find" type="search" value={find} onChange={(e) => setFind(e.target.value)} placeholder="Find a command, file or error" aria-label="Find a command, file or error" />
        <Btn icon="warn" disabled={!failures.length} onClick={nextFailure}>Next failure</Btn>
        <Btn onClick={() => setFolded(folded.size ? new Set() : new Set(b.turns.map((t) => t.id)))}>{folded.size ? "Unfold all" : "Fold all"}</Btn>
      </div>
      <div className="trs-split">
        <div className="trs-list" ref={list} role="tree" aria-label="Steps" tabIndex={0} onKeyDown={onKey}>
          <button className={"trs-row trs-all" + (sel === "s" ? " on" : "")} data-id="s" onClick={() => setSel("s")}>
            <span className="trs-ic"><Ico name="activity" size={14} /></span><span className="trs-text"><b>Whole session</b></span><span className="num">{money(b.cost)}</span>
          </button>
          <WindowedRows rows={rows} offsets={offsets} owner={owner} view={view} base={base()} boxRef={box}
            render={(r) => <Line key={r.id} r={r} on={sel === r.id} closed={r.k === "turn" && folded.has(r.turn.id) && !narrowed} narrowed={narrowed}
              setSel={jump} toggleTurn={toggleTurn} toggleGroup={toggleGroup} />} />
          {rows.length === 0 && <p className="empty">Nothing matches. Show everything or change the search.</p>}
        </div>
        <div className="trs-pane" key={sel}><Inspector d={d} sel={sel} jump={jump} /></div>
      </div>
    </div>
  );
}

// A session can hold thousands of steps. Every row has a fixed height, so which ones are on screen is a sum, and only those are drawn.
const STICKY = 64, OVER = 600;
function rowHeight(r: Row): number {
  if (r.k === "turn") return STICKY;
  if (r.k === "say") return 72;
  if (r.k === "group") return 44;
  const two = r.span.failed || (r.span.kind === "shell" && !!r.span.target && r.span.target !== r.span.title);
  return two ? 60 : 48;
}

/** First index whose row ends after `y`. */
function at(offsets: Float64Array, y: number): number {
  let lo = 0, hi = offsets.length - 1;
  while (lo < hi) { const mid = (lo + hi) >> 1; if (offsets[mid + 1] <= y) lo = mid + 1; else hi = mid; }
  return lo;
}

function WindowedRows({ rows, offsets, owner, view, base, boxRef, render }: {
  rows: Row[]; offsets: Float64Array; owner: number[]; view: { top: number; h: number }; base: number; boxRef: React.RefObject<HTMLDivElement | null>; render: (r: Row) => ReactNode;
}) {
  const y = view.top - base;
  const first = Math.min(rows.length, Math.max(0, at(offsets, y - OVER))), last = Math.min(rows.length, at(offsets, y + view.h + OVER) + 1);
  // The prompt you are inside stays pinned at the top, as it did when every row was drawn.
  const here = rows.length ? owner[Math.min(rows.length - 1, at(offsets, Math.max(0, y)))] : -1;
  const pinned = here >= 0 && rows[here].k === "turn" && offsets[here] < y ? rows[here] : null;
  const out: ReactNode[] = [];
  for (let i = first; i < last; i++) {
    const r = rows[i];
    out.push(<div key={r.id} className={"trs-vi" + (r.k === "turn" ? " full" : "")} role="presentation" style={{ top: offsets[i], height: offsets[i + 1] - offsets[i] }}>{render(r)}</div>);
  }
  return (
    <>
      <div className="trs-stick" role="presentation">{pinned && render(pinned)}</div>
      <div className="trs-vbox" ref={boxRef} style={{ height: offsets[rows.length] }}>{out}</div>
    </>
  );
}

/** Every prompt as one bar, tall as what it cost. It always fits the width, so 5 prompts and 500 read the same way. */
function SessionMap({ d, sel, onPick }: { d: Detail; sel: string; onPick: (t: number) => void }) {
  const b = d.detail, n = b.turns.length;
  const byCost = b.cost > 0;
  const size = (t: Turn) => (byCost ? t.cost : t.seconds);
  const biggest = Math.max(...b.turns.map(size), 1e-9);
  const current = /^t(\d+)/.exec(sel)?.[1];
  const [near, setNear] = useState<number | null>(null);
  const strip = useRef<HTMLDivElement>(null);
  // Bars can be a pixel wide, so the pointer picks by position instead of by button.
  const slot = (x: number) => { const r = strip.current!.getBoundingClientRect(); return Math.min(n - 1, Math.max(0, Math.floor(((x - r.left) / r.width) * n))); };
  const at = near ?? (current !== undefined ? Number(current) : null);
  const t = at !== null ? b.turns[at] : null;
  const failed = t ? t.spans.filter((x) => x.failed).length : 0;
  const move = (e: KeyboardEvent) => {
    const i = current === undefined ? -1 : Number(current);
    const to = e.key === "ArrowRight" ? i + 1 : e.key === "ArrowLeft" ? i - 1 : e.key === "Home" ? 0 : e.key === "End" ? n - 1 : null;
    if (to === null) return;
    e.preventDefault(); onPick(Math.min(n - 1, Math.max(0, to)));
  };
  return (
    <div className="trs-map">
      <div className={"trs-strip" + (n > 120 ? " dense" : "")} ref={strip} style={{ maxWidth: n * 32 }} role="group" tabIndex={0} aria-label={`Prompts, tall by ${byCost ? "cost" : "time"}. Left and right arrows move between them.`}
        onKeyDown={move} onPointerMove={(e) => setNear(slot(e.clientX))} onPointerLeave={() => setNear(null)} onClick={(e) => onPick(slot(e.clientX))}>
        {b.turns.map((x) => (
          <span key={x.id} aria-hidden="true" className={(String(x.id) === current ? "on " : "") + (x.spans.some((s) => s.failed) ? "bad" : "")}>
            <i style={{ height: `${Math.max(10, Math.sqrt(size(x) / biggest) * 100)}%` }} />
          </span>
        ))}
      </div>
      <p className="trs-map-info">
        {t ? <><b>Prompt {t.id + 1}</b> of {n}<span>{byCost ? money(t.cost) : duration(t.seconds)}{byCost ? `, ${duration(t.seconds)}` : ""}{failed ? `, ${failed} failed` : ""}</span><em>{t.prompt}</em></>
          : <span className="faint">{n} prompts, each bar as tall as what it cost. Pick one to jump to it.</span>}
      </p>
    </div>
  );
}

const Line = memo(function Line({ r, on: picked, closed, setSel, narrowed, toggleTurn, toggleGroup }: {
  r: Row; on: boolean; closed: boolean; narrowed: boolean; setSel: (id: string) => void; toggleTurn: (t: number) => void; toggleGroup: (id: string) => void;
}) {
  const on = picked ? " on" : "";
  if (r.k === "say") return <button className="trs-say" tabIndex={-1} onClick={() => setSel(r.next)}>{r.text}</button>;
  if (r.k === "turn") {
    return (
      <div className={"trs-turn" + on} data-id={r.id} role="treeitem" aria-level={1} aria-selected={!!on} aria-expanded={!closed}>
        <button className="trs-chev" aria-label={closed ? "Unfold prompt" : "Fold prompt"} disabled={narrowed} onClick={() => toggleTurn(r.turn.id)}><Ico name="chevron" size={14} still /></button>
        <button className="trs-turn-main" onClick={() => setSel(r.id)}>
          <b>{r.turn.prompt}</b>
          <small>Prompt {r.turn.id + 1}, {r.turn.spans.length} step{r.turn.spans.length === 1 ? "" : "s"}, {duration(r.turn.seconds)}, {money(r.turn.cost)}</small>
        </button>
      </div>
    );
  }
  if (r.k === "group") {
    return (
      <button className={"trs-row trs-group" + on} data-id={r.id} role="treeitem" aria-level={2} aria-selected={!!on} aria-expanded={r.open} onClick={() => { toggleGroup(r.id); setSel(r.id); }}>
        <span className="trs-ic"><Ico name="chevron" size={14} still /></span><span className="trs-text"><b>{groupLabel(r.spans)}</b></span>
        <span className="trs-time">{msDuration(r.spans.reduce((a, s) => a + s.ms, 0))}</span>
      </button>
    );
  }
  const s = r.span, at = timing(r.turn, s);
  return (
    <button className={"trs-row" + on + (s.failed ? " failed" : "") + (r.nested ? " nested" : "")} data-id={r.id} role="treeitem" aria-level={r.nested ? 3 : 2} aria-selected={!!on} onClick={() => setSel(r.id)}>
      <span className="trs-ic"><Ico name={s.failed ? "warn" : ICON[s.kind]} size={14} still /></span>
      <span className="trs-text">
        <b>{s.title}</b>
        {s.failed ? <small className="trs-err">{errorLine(s)}</small> : s.kind === "shell" && s.target && s.target !== s.title && <small className="mono">{s.target}</small>}
      </span>
      {(s.added > 0 || s.removed > 0) && <span className="trs-delta"><i className="ok">+{s.added}</i> <i className="bad">−{s.removed}</i></span>}
      <span className={"trs-time" + (s.ms >= SLOW_MS ? " warn" : "")}>{msDuration(s.ms)}</span>
      <span className="trs-bar" aria-hidden="true"><i className={s.ms >= SLOW_MS ? "slow" : ""} style={{ left: `${at.left * 100}%`, width: `${at.width * 100}%` }} /></span>
    </button>
  );
});

// MARK: what is picked

function Inspector({ d, sel, jump }: { d: Detail; sel: string; jump: (id: string) => void }) {
  const b = d.detail;
  const step = /^t(\d+)s(\d+)$/.exec(sel);
  if (step && b.turns[+step[1]]?.spans[+step[2]]) return <StepPane d={d} t={+step[1]} i={+step[2]} jump={jump} />;
  const group = /^t(\d+)g(\d+)$/.exec(sel);
  if (group && b.turns[+group[1]]) return <TurnPane d={d} t={+group[1]} jump={jump} />;
  const turn = /^t(\d+)$/.exec(sel);
  if (turn && b.turns[+turn[1]]) return <TurnPane d={d} t={+turn[1]} jump={jump} />;
  return <SessionPane d={d} jump={jump} />;
}

const Facts = ({ items }: { items: [string, string, ("bad" | "warn")?][] }) =>
  <dl className="trs-facts">{items.map(([k, v, tone]) => <div key={k}><dt>{k}</dt><dd className={tone ?? ""}>{v}</dd></div>)}</dl>;

function Failures({ list, jump }: { list: { span: Span; id: string }[]; jump: (id: string) => void }) {
  if (!list.length) return null;
  const groups = failureGroups(list);
  return (
    <section><h3>What failed</h3>
      <ul className="trs-links">{groups.slice(0, 8).map((g) => <li key={g.id}><button onClick={() => jump(g.id)}><b>{g.title}{g.count > 1 && <span className="trs-times">{g.count} times</span>}</b><small className="bad">{g.line}</small></button></li>)}</ul>
      {groups.length > 8 && <p className="faint">and {groups.length - 8} more. Use Next failure in Steps to go through them.</p>}
    </section>
  );
}

function SessionPane({ d, jump }: { d: Detail; jump: (id: string) => void }) {
  const b = d.detail, f = d.facts;
  const all = allSteps(b);
  const byKey = timeByKey(b).slice(0, 6), top = Math.max(...byKey.map((k) => k.ms), 1);
  const again = repeats(b).slice(0, 4);
  const slowest = [...all].sort((a, c) => c.span.ms - a.span.ms).filter((x) => x.span.ms >= 5000).slice(0, 5);
  const last = [...b.turns].reverse().find((t) => t.reply);
  const times = d.usual_cost > 0 ? d.cost / d.usual_cost : 0; // both without helpers
  return (
    <>
      {last && <section><h3>Where it ended up</h3><Fold><Markdown text={last.reply.slice(0, 2000)} /></Fold></section>}
      <Facts items={[["Working time", duration(b.seconds)], ["Waiting on you", duration(f.wait_seconds)], ["Cost", money(b.cost), times > 2 ? "warn" : undefined],
        ["Against your usual", times ? `${times.toFixed(1)}×` : "–", times > 2 ? "warn" : undefined], ["Steps", int(allSteps(b).length)], ["Failed", int(b.failed), b.failed ? "bad" : undefined],
        ["Peak context", tokens(f.peak_context), f.peak_context > 150_000 ? "warn" : undefined], ["Cache hit rate", f.cache_hit_rate === null ? "–" : pct(f.cache_hit_rate)]]} />
      <Failures list={all.filter((x) => x.span.failed)} jump={jump} />
      {again.length > 0 && <section><h3>Run again and again</h3>
        <ul className="trs-links">{again.map((g) => <li key={g.what}><button onClick={() => jump(g.id)}><b className="mono">{g.what}</b><small>{g.count} times{g.failed ? `, ${g.failed} failed` : ""}</small></button></li>)}</ul></section>}
      {byKey.length > 0 && <section><h3>Where the tool time went</h3>
        <ul className="trs-bars">{byKey.map((k) => <li key={k.key}><span title={k.key}>{k.key}</span><Meter value={k.ms / top} /><b>{msDuration(k.ms)}</b><small>{k.count}×</small></li>)}</ul></section>}
      {slowest.length > 0 && <section><h3>Slowest steps</h3>
        <ul className="trs-links">{slowest.map(({ span, id, turn }) => <li key={id}><button onClick={() => jump(id)}><b>{span.title}</b><small>{msDuration(span.ms)}, prompt {turn.id + 1}</small></button></li>)}</ul></section>}
      {f.compactions > 0 && <p className="faint">The context was compacted {f.compactions === 1 ? "once" : `${f.compactions} times`}.</p>}
    </>
  );
}

function TurnPane({ d, t, jump }: { d: Detail; t: number; jump: (id: string) => void }) {
  const turn = d.detail.turns[t];
  const steps = turn.spans.map((span, i) => ({ span, id: stepId(t, i) }));
  const changed = new Map<string, [number, number]>();
  for (const s of turn.spans) if (s.kind === "edit" && !s.failed) { const c = changed.get(s.target) ?? [0, 0]; changed.set(s.target, [c[0] + s.added, c[1] + s.removed]); }
  return (
    <>
      <header><h2>Prompt {t + 1} of {d.detail.turns.length}</h2><small className="faint">{clock(turn.at)}</small></header>
      <Fold><div className="trs-ask">{turn.prompt}</div></Fold>
      <Facts items={[["Time", duration(turn.seconds)], ["Cost", money(turn.cost)], ["Model calls", int(turn.replies)], ["Steps", int(turn.spans.length)],
        ["Tokens read", tokens(turn.in_tokens)], ["Tokens written", tokens(turn.out_tokens)], ["Largest request", tokens(turn.peak_context), turn.peak_context > 150_000 ? "warn" : undefined], ["Memory peak", turn.rss_peak ? bytes(turn.rss_peak) : "–"]]} />
      {turn.reply && <section><h3>What the agent answered</h3><Fold><Markdown text={turn.reply} /></Fold></section>}
      {changed.size > 0 && <section><h3>Files it changed</h3>
        <ul className="trs-files">{[...changed].map(([p, [a, r]]) => <li key={p}><span className="mono" title={p}>{p}</span><i className="ok">+{a}</i><i className="bad">−{r}</i></li>)}</ul></section>}
      <Failures list={steps.filter((x) => x.span.failed)} jump={jump} />
    </>
  );
}

function StepPane({ d, t, i, jump }: { d: Detail; t: number; i: number; jump: (id: string) => void }) {
  const turn = d.detail.turns[t], s = turn.spans[i];
  const [raw, setRaw] = useState(false);
  const sent = d.detail.helpers.filter((h) => h.span === s.id);
  // The nearest thing the agent said before this step is why it did it.
  const why = [...turn.spans.slice(0, i + 1)].reverse().find((x) => x.say)?.say;
  const order = allSteps(d.detail).map((x) => x.id), here = order.indexOf(stepId(t, i));
  const json = { tool: s.name, input: s.input, output: s.output, failed: s.failed, declined: s.denied, duration_ms: Math.round(s.ms), started: s.at };
  return (
    <>
      <header>
        <h2>{s.title}</h2>
        <small className="faint">{s.name.replace("mcp__", "")}, {clock(s.at)}, took {msDuration(s.ms)}, prompt {t + 1}</small>
      </header>
      {s.failed && <div className="trs-alert" role="alert"><Ico name="warn" size={16} /><span><b>{s.denied ? "You declined this" : "This failed"}</b>{!s.denied && <small className="mono">{errorLine(s)}</small>}</span></div>}
      {why && <section><h3>Why</h3><p className="trs-why">{why}</p></section>}
      <Seg<"read" | "raw"> value={raw ? "raw" : "read"} onChange={(v) => setRaw(v === "raw")} options={[{ id: "read", label: "Readable" }, { id: "raw", label: "Raw" }]} />
      {raw ? <Fold><div className="tr-json"><JsonTree value={json} /></div></Fold> : <>
        <section><div className="trs-sec"><h3>{s.kind === "shell" ? "Command" : s.kind === "edit" ? "Change" : "Asked for"}</h3><Btn icon="copy" onClick={() => copy(s.input)}>Copy</Btn></div>
          <Fold>{s.kind === "edit" ? <Diff text={s.input} /> : <Code text={pretty(s.input)} />}</Fold></section>
        <section><div className="trs-sec"><h3>Came back</h3><Btn icon="copy" onClick={() => copy(s.output)}>Copy</Btn></div>
          <Fold end={s.failed}><Code text={pretty(s.output)} bad={s.failed} /></Fold>
          {s.output.startsWith("…") && <small className="faint">Showing the end of the output.</small>}</section>
      </>}
      {sent.map((h, i) => <HelperPane key={i} h={h} />)}
      <div className="trs-step-nav">
        <Btn disabled={here <= 0} onClick={() => jump(order[here - 1])}>Previous step</Btn>
        <Btn disabled={here >= order.length - 1} onClick={() => jump(order[here + 1])}>Next step</Btn>
      </div>
    </>
  );
}

/** What a helper did with the job it was given: the sums, then its tool calls in order. */
function HelperPane({ h }: { h: Helper }) {
  return (
    <section>
      <h3>What the helper did: {h.label}</h3>
      <dl className="trs-facts">
        <div><dt>Ran for</dt><dd>{msDuration(new Date(h.to).getTime() - new Date(h.from).getTime())}</dd></div>
        <div><dt>Model requests</dt><dd>{int(h.requests)}</dd></div>
        <div><dt>Tokens</dt><dd>{tokens(h.input + h.output + h.cache_read + h.cache_write)}</dd></div>
        <div><dt>Cost</dt><dd>{money(h.cost)}</dd></div>
      </dl>
      <Fold>
        <ul className="trs-files">{h.steps.map((s, i) => (
          <li key={i} className={s.failed ? "trs-failed" : ""} title={s.target}><span>{s.title}</span><i>{s.failed ? "failed, " : ""}{msDuration(s.ms)}</i></li>
        ))}</ul>
      </Fold>
    </section>
  );
}

/** Long content is cut short and opened on request, so the pane stays the only thing that scrolls.
 *  `end` keeps the last lines in sight, which is where a failure says why. */
export function Fold({ end, children }: { end?: boolean; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  const [cut, setCut] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = box.current;
    if (!el || open) return;
    const measure = () => { setCut(el.scrollHeight > el.clientHeight + 1); el.scrollTop = end ? el.scrollHeight : 0; };
    measure();
    const seen = new ResizeObserver(measure);
    seen.observe(el.firstElementChild ?? el);
    return () => seen.disconnect();
  }, [open, end, children]);
  return (
    <div>
      <div ref={box} className={"trs-fold" + (open ? " open" : cut ? (end ? " cut-top" : " cut") : "")}><div>{children}</div></div>
      {(cut || open) && <button className="trs-more" aria-expanded={open} onClick={() => setOpen(!open)}>{open ? "Show less" : "Show all"}</button>}
    </div>
  );
}

/** The core writes an edit as the path, then "− old" and "+ new" blocks. */
export function Diff({ text }: { text: string }) {
  let tone = "";
  return <pre className="tr-code" tabIndex={0}>{text.split("\n").map((line, n) => {
    if (line.startsWith("− ")) tone = "del"; else if (line.startsWith("+ ")) tone = "add";
    return <span key={n} className={"trs-diff " + tone}>{line || " "}</span>;
  })}</pre>;
}

/** Tool input that is JSON reads better laid out; anything else stays as it was. */
export function pretty(s: string): string { const t = s.trim(); if (!/^[{[]/.test(t)) return s; try { return JSON.stringify(JSON.parse(t), null, 2); } catch { return s; } }
