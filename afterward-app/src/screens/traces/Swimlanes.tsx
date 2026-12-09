// Every session on one clock: a lane for each project, the running agents lit, the past ones behind them.
import { useRef, useState } from "react";
import type { PointerEvent as Pointer } from "react";
import { Btn, Card, Drawer, Seg, useLoad } from "../../kit";
import { ago, bytes } from "../../format";
import { dateTime, duration, money } from "./fmt";
import { tr } from "./api";
import { sampleHistory, sampleTimeline } from "./sample";
import { Toast } from "./parts";
import { TraceView } from "./Trace";
import { AgentLink, Go, ProjectLink, projectHref, SessionLink, useParam } from "../../links";
import type { AgentState, History, HistoryArgs, LiveAgent, Note, Timeline, TimelineSession } from "./types";

const RANGES = [{ id: "6", label: "6 hours" }, { id: "24", label: "24 hours" }, { id: "72", label: "3 days" }, { id: "168", label: "7 days" }];
const LANES = 14;
/** The closest zoom, and how far the pointer must travel before a press counts as a drag and not a click. */
const NARROWEST = 5 * 60, SLOP = 5;
const STATE: Record<AgentState, string> = { needs_input: "Waiting for you", working: "Working", idle: "Idle", unknown: "Running" };
const URGENT: Record<AgentState, number> = { needs_input: 0, working: 1, idle: 2, unknown: 3 };

interface Item extends TimelineSession { live: LiveAgent | null }
export interface Window { from: number; to: number }
interface Lane { project: string; rows: Item[][]; urgent: number; last: number; running: number }

/** A running agent that the window's sessions do not include: quiet for longer than the view, or with no log at all. */
const bare = (a: LiveAgent, now: number): Item => ({
  file: a.session_file ?? "", title: a.title ?? `${a.kind} (process ${a.pid})`, agent: a.kind, project: a.project || "No folder", first: now - a.elapsed, last: now,
  spans: [], cost: a.cost ?? 0, outcome: "Running", tone: "blue", errors: 0, live: a,
});

/** One lane per project; sessions that overlap in time go on rows under each other. */
export function lanes(data: Timeline, agents: LiveAgent[], view: Window = data): Lane[] {
  const live = new Map(agents.filter((a) => a.session_file).map((a) => [a.session_file!, a]));
  const items: Item[] = data.sessions.map((s) => ({ ...s, project: s.project || "No folder", live: live.get(s.file) ?? null }));
  const listed = new Set(items.map((i) => i.file));
  items.push(...agents.filter((a) => !a.session_file || !listed.has(a.session_file)).map((a) => bare(a, data.to)));
  const end = (i: Item) => (i.live ? data.to : i.last);
  const by = new Map<string, Item[]>();
  for (const i of items.filter((i) => i.first <= view.to && end(i) >= view.from)) by.set(i.project, [...(by.get(i.project) ?? []), i]);
  // Bars closer than this would look like one.
  const gap = (view.to - view.from) / 300;
  return [...by].map(([project, list]) => {
    const rows: Item[][] = [];
    for (const item of [...list].sort((a, b) => a.first - b.first)) {
      const row = rows.find((r) => end(r[r.length - 1]) + gap < Math.max(item.first, view.from));
      if (row) row.push(item); else rows.push([item]);
    }
    return { project, rows, urgent: Math.min(9, ...list.map((i) => (i.live ? URGENT[i.live.state] : 9))), last: Math.max(...list.map(end)), running: list.filter((i) => i.live).length };
  }).sort((a, b) => a.urgent - b.urgent || b.last - a.last);
}

/** Round times to mark on the axis: minutes when zoomed in close, hours for a day, midnights for long ranges. */
export function ticks(from: number, to: number): { at: number; label: string }[] {
  const hours = (to - from) / 3600;
  const step = hours <= 0.25 ? 2 : hours <= 0.5 ? 5 : hours <= 1 ? 10 : hours <= 2 ? 15 : hours <= 3 ? 30 : hours <= 8 ? 60 : hours <= 30 ? 180 : hours <= 96 ? 720 : 1440;
  const d = new Date(from * 1000);
  d.setSeconds(0, 0);
  // Step through the clock, not through seconds, so marks stay round across a change of daylight saving.
  const since = d.getHours() * 60 + d.getMinutes();
  d.setHours(0, (Math.floor(since / step) + 1) * step);
  const out = [];
  for (; d.getTime() / 1000 < to; d.setMinutes(d.getMinutes() + step)) {
    const midnight = d.getHours() === 0 && d.getMinutes() === 0;
    out.push({ at: d.getTime() / 1000, label: midnight || step >= 1440 ? d.toLocaleDateString(undefined, { weekday: "short", day: "numeric" })
      : d.toLocaleTimeString(undefined, step < 60 ? { hour: "numeric", minute: "2-digit" } : { hour: "numeric" }) });
  }
  return out;
}

const clock = (t: number, withDay: boolean) => new Date(t * 1000).toLocaleString(undefined, { ...(withDay ? { weekday: "short" } : {}), hour: "numeric", minute: "2-digit" });
const between = (w: Window) => {
  const days = new Date(w.from * 1000).toDateString() !== new Date(w.to * 1000).toDateString();
  return `${clock(w.from, days)} to ${clock(w.to, days)}`;
};

/** Press and drag across the chart to pick a stretch of time. A press that does not move stays a click. */
function useDragZoom(view: Window, zoom: (w: Window) => void) {
  const track = useRef<HTMLSpanElement>(null);
  const press = useRef<{ x: number; id: number } | null>(null);
  const dragged = useRef(false);
  const [sel, setSel] = useState<{ a: number; b: number } | null>(null);
  const box = () => track.current!.getBoundingClientRect();
  const frac = (x: number) => Math.max(0, Math.min(1, (x - box().left) / box().width));
  const time = (f: number) => view.from + f * (view.to - view.from);
  const stop = () => { press.current = null; setSel(null); };
  const handlers = {
    onPointerDown: (e: Pointer<HTMLDivElement>) => {
      dragged.current = false;
      if (e.button !== 0 || !track.current || e.clientX < box().left || e.clientX > box().right) return;
      press.current = { x: e.clientX, id: e.pointerId };
    },
    onPointerMove: (e: Pointer<HTMLDivElement>) => {
      const p = press.current;
      if (!p) return;
      if (!(e.buttons & 1)) return stop();
      if (!dragged.current && Math.abs(e.clientX - p.x) < SLOP) return;
      // Captured only once it is a drag, so an ordinary click still reaches the bar under it.
      if (!dragged.current) e.currentTarget.setPointerCapture(p.id);
      dragged.current = true;
      setSel({ a: frac(p.x), b: frac(e.clientX) });
    },
    onPointerUp: () => {
      if (sel) {
        let from = time(Math.min(sel.a, sel.b)), to = time(Math.max(sel.a, sel.b));
        if (to - from < NARROWEST) { const mid = (from + to) / 2; from = mid - NARROWEST / 2; to = mid + NARROWEST / 2; }
        zoom({ from: Math.round(from), to: Math.round(to) });
      }
      stop();
      // The click that ends a drag arrives right after this; anything later (a key press on a bar) is a real choice.
      window.setTimeout(() => { dragged.current = false; });
    },
    onPointerCancel: stop,
    onClickCapture: (e: { stopPropagation: () => void; preventDefault: () => void }) => {
      if (dragged.current) { e.stopPropagation(); e.preventDefault(); dragged.current = false; }
    },
  };
  const picked = sel && { left: Math.min(sel.a, sel.b) * 100, width: Math.abs(sel.b - sel.a) * 100, label: between({ from: time(Math.min(sel.a, sel.b)), to: time(Math.max(sel.a, sel.b)) }) };
  return { track, handlers, picked };
}

export function Swimlanes({ agents, onStop }: { agents: LiveAgent[]; onStop: (a: LiveAgent) => void }) {
  const [hours, setHours] = useState("24");
  const [all, setAll] = useState(false);
  // Each zoom is kept, so "Zoom out" goes back one step.
  const [zooms, setZooms] = useState<Window[]>([]);
  // In the address, so a reload or the back button returns to the same trace.
  const [picked, setPicked] = useParam("trace");
  const state = useLoad(() => tr<Timeline>("timeline", { hours: +hours }, () => sampleTimeline(+hours)), [hours], 15_000);
  const d = state.data;
  const zoomed = zooms[zooms.length - 1] ?? null;
  const view: Window = zoomed ?? d ?? { from: 0, to: 1 };
  const found = d ? lanes(d, agents, view) : [];
  const key = (i: Item) => i.file || `pid${i.live?.pid}`;
  // Looked up in the whole range, so zooming elsewhere does not close an open trace.
  const pick = d && picked ? lanes(d, agents).flatMap((l) => l.rows.flat()).find((i) => key(i) === picked) ?? null : null;
  const left = (t: number) => ((Math.max(view.from, Math.min(view.to, t)) - view.from) / (view.to - view.from)) * 100;
  const drag = useDragZoom(view, (w) => setZooms((z) => [...z, w]));
  return (
    <Card className="swim">
      <div className="swim-head">
        <b>Timeline</b>
        <span className="swim-legend faint"><span><i className="working" />Working</span><span><i className="needs_input" />Waiting for you</span><span><i className="idle" />Running, idle</span><span><i />Past</span></span>
        <Seg value={hours} onChange={(v) => { setHours(v); setZooms([]); }} options={RANGES} />
      </div>
      {d && (
        <div className="swim-zoom">
          {zoomed ? <><span className="num">{between(zoomed)}</span><Btn onClick={() => setZooms(zooms.slice(0, -1))}>Zoom out</Btn>{zooms.length > 1 && <Btn onClick={() => setZooms([])}>Show all</Btn>}</>
            : <span className="faint">Drag across the chart to look closer.</span>}
        </div>
      )}
      {!d && <p className="empty tr-pad">Reading your sessions…</p>}
      {d && found.length === 0 && <p className="empty tr-pad">No sessions in this time. {zoomed ? "Zoom out to see more." : "Choose a longer range."}</p>}
      {d && found.length > 0 && (
        <div className="swim-body" {...drag.handlers}>
          {drag.picked && (
            <div className="swim-pick" aria-hidden><span /><span><i style={{ left: `${drag.picked.left}%`, width: `${drag.picked.width}%` }}><b className="num">{drag.picked.label}</b></i></span></div>
          )}
          <div className="swim-axis"><span />
            <span className="swim-track" ref={drag.track}>{ticks(view.from, view.to).map((t) => <span key={t.at} className="faint" style={{ left: `${left(t.at)}%` }}>{t.label}</span>)}</span>
          </div>
          {(all ? found : found.slice(0, LANES)).map((lane) => (
            <div className="swim-lane" key={lane.project}>
              <span className="swim-name">
                <b>{lane.project === "No folder" ? lane.project : <Go to={projectHref(lane.project)} title={`Sessions in ${lane.project}`}>{lane.project}</Go>}</b>
                {lane.running > 0 && <small className="faint">{lane.running} running</small>}
              </span>
              <span className="swim-track">
                {ticks(view.from, view.to).map((t) => <i key={t.at} className="swim-grid" style={{ left: `${left(t.at)}%` }} />)}
                {lane.rows.map((row, n) => (
                  <span className="swim-row" key={n}>
                    {row.map((i) => {
                      const width = Math.max(0.6, left(i.live ? d.to : i.last) - left(i.first)), start = Math.min(left(i.first), 100 - width);
                      const inside = (t: number) => Math.max(0, Math.min(100, ((left(t) - start) / width) * 100));
                      return (
                        <button type="button" key={key(i)} className={"swim-bar" + (i.live ? " live " + i.live.state : "") + (i.spans.length ? "" : " solid") + (key(i) === picked ? " on" : "")}
                          style={{ left: `${start}%`, width: `${width}%` }} onClick={() => setPicked(key(i))}
                          title={`${i.title}\n${i.live ? STATE[i.live.state] : i.outcome}, ${duration(i.last - i.first)}, ${money(i.cost)}`} aria-label={`${i.title}, ${i.live ? STATE[i.live.state] : i.outcome}`}>
                          {i.spans.filter(([a, b]) => b >= view.from && a <= view.to).map(([a, b]) => <i key={a} style={{ left: `${inside(a)}%`, width: `${Math.max(0, inside(b) - inside(a))}%` }} />)}
                          {width > 9 && <em>{i.title}</em>}
                        </button>
                      );
                    })}
                  </span>
                ))}
              </span>
            </div>
          ))}
        </div>
      )}
      {d && (found.length > LANES || d.total > d.sessions.length) && (
        <div className="swim-foot">
          {found.length > LANES && <Btn onClick={() => setAll(!all)}>{all ? "Show fewer projects" : `Show ${found.length - LANES} more projects`}</Btn>}
          {d.total > d.sessions.length && <span className="faint">The latest {d.sessions.length} of {d.total} sessions.</span>}
        </div>
      )}
      <Drawer open={!!pick} onClose={() => setPicked(null)} title={pick?.live ? STATE[pick.live.state] : "Past session"}>
        {pick && <Picked key={key(pick)} item={pick} now={d!.to} onStop={(a) => { setPicked(null); onStop(a); }} onClose={() => setPicked(null)} />}
      </Drawer>
    </Card>
  );
}

/** The trace of the bar you chose, with what the process is doing now on top. */
function Picked({ item, now, onStop, onClose }: { item: Item; now: number; onStop: (a: LiveAgent) => void; onClose: () => void }) {
  const [note, setNote] = useState<Note | null>(null);
  const [toast, setToast] = useState<string | null>(null);
  const say = (t: string) => { setToast(t); window.setTimeout(() => setToast(null), 4000); };
  const ask = (more: Partial<HistoryArgs>) => {
    const args: HistoryArgs = { agent: "", query: "", mark: "any", folder_deleted: false, day: null, period: 90, limit: 1, ...more };
    return tr<History>("history", args, () => sampleHistory(args));
  };
  const one = useLoad(() => ask({ session: item.file || "none" }), [item.file], 20_000);
  // Other sessions of the same project: for comparing, and for a process that has no log of its own.
  const near = useLoad(() => ask({ project: item.project, limit: 30 }), [item.project]);
  const found = item.file ? one.data?.rows.find((r) => r.id === item.file) ?? null : null;
  const row = found && note ? { ...found, note } : found;
  const live = item.live;
  const strip = live && (
    <div className="swim-now">
      <div>
        <b>{STATE[live.state]}</b>
        <span>process {live.pid}</span><span>{Math.round(live.cpu)}% CPU</span><span>{bytes(live.rss)}</span><span>open {duration(live.elapsed)}</span>
        {live.git && <span>{live.git.summary} on {live.git.branch}</span>}
      </div>
      <Btn onClick={() => onStop(live)}>Stop agent</Btn>
    </div>
  );
  if (row) return (
    <>
      {strip}
      <TraceView row={row} others={near.data?.rows ?? [row]} toast={say} onNote={(_, n) => setNote(n)} onTrashed={onClose} />
      <Toast text={toast} />
    </>
  );
  if (item.file && !one.data && !one.error) return <>{strip}<p className="dim">Reading the trace…</p></>;
  return (
    <>
      {strip}
      <b>{item.title}</b>
      <p className="dim">{live ? `Afterward found no trace for this process. ${item.agent} may not write a log it can read, or the session has not said anything yet.` : "That session's log is no longer on this Mac."}</p>
      <dl className="swim-facts">
        <dt>Agent</dt><dd><AgentLink name={item.agent === "Claude" ? "Claude Code" : item.agent} /></dd>
        <dt>Project</dt><dd><ProjectLink name={item.project} /></dd>
        <dt>Started</dt><dd>{dateTime(new Date(item.first * 1000).toISOString())}</dd>
        <dt>{live ? "Open for" : "Lasted"}</dt><dd>{duration((live ? now : item.last) - item.first)}</dd>
      </dl>
      {!!near.data?.rows.length && <>
        <b>Latest traces in {item.project}</b>
        <ul className="swim-near">{near.data.rows.slice(0, 8).map((r) => (
          <li key={r.id}><SessionLink file={r.id}>{r.title}</SessionLink><small className="faint">{ago(r.last)}, {money(r.cost)}</small></li>
        ))}</ul>
      </>}
    </>
  );
}
