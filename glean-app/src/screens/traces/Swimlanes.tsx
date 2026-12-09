// Every session on one clock: a lane for each project, the running agents lit, the past ones behind them.
import { useState } from "react";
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
const STATE: Record<AgentState, string> = { needs_input: "Waiting for you", working: "Working", idle: "Idle", unknown: "Running" };
const URGENT: Record<AgentState, number> = { needs_input: 0, working: 1, idle: 2, unknown: 3 };

interface Item extends TimelineSession { live: LiveAgent | null }
interface Lane { project: string; rows: Item[][]; urgent: number; last: number; running: number }

/** A running agent that the window's sessions do not include: quiet for longer than the view, or with no log at all. */
const bare = (a: LiveAgent, now: number): Item => ({
  file: a.session_file ?? "", title: a.title ?? `${a.kind} (process ${a.pid})`, agent: a.kind, project: a.project || "No folder", first: now - a.elapsed, last: now,
  spans: [], cost: a.cost ?? 0, outcome: "Running", tone: "blue", errors: 0, live: a,
});

/** One lane per project; sessions that overlap in time go on rows under each other. */
export function lanes(data: Timeline, agents: LiveAgent[]): Lane[] {
  const live = new Map(agents.filter((a) => a.session_file).map((a) => [a.session_file!, a]));
  const items: Item[] = data.sessions.map((s) => ({ ...s, project: s.project || "No folder", live: live.get(s.file) ?? null }));
  const listed = new Set(items.map((i) => i.file));
  items.push(...agents.filter((a) => !a.session_file || !listed.has(a.session_file)).map((a) => bare(a, data.to)));
  const by = new Map<string, Item[]>();
  for (const i of items) by.set(i.project, [...(by.get(i.project) ?? []), i]);
  // Bars closer than this would look like one.
  const gap = (data.to - data.from) / 300;
  return [...by].map(([project, list]) => {
    const rows: Item[][] = [];
    const end = (i: Item) => (i.live ? data.to : i.last);
    for (const item of [...list].sort((a, b) => a.first - b.first)) {
      const row = rows.find((r) => end(r[r.length - 1]) + gap < Math.max(item.first, data.from));
      if (row) row.push(item); else rows.push([item]);
    }
    return { project, rows, urgent: Math.min(9, ...list.map((i) => (i.live ? URGENT[i.live.state] : 9))), last: Math.max(...list.map(end)), running: list.filter((i) => i.live).length };
  }).sort((a, b) => a.urgent - b.urgent || b.last - a.last);
}

/** Round times to mark on the axis: whole hours for short ranges, midnights for long ones. */
export function ticks(from: number, to: number): { at: number; label: string }[] {
  const hours = (to - from) / 3600;
  const step = hours <= 6 ? 1 : hours <= 24 ? 3 : hours <= 72 ? 12 : 24;
  const d = new Date(from * 1000);
  d.setMinutes(0, 0, 0);
  d.setHours(Math.ceil((d.getHours() + 1) / step) * step);
  const out = [];
  for (; d.getTime() / 1000 < to; d.setHours(d.getHours() + step)) {
    const midnight = d.getHours() === 0;
    out.push({ at: d.getTime() / 1000, label: midnight || step >= 24 ? d.toLocaleDateString(undefined, { weekday: "short", day: "numeric" }) : d.toLocaleTimeString(undefined, { hour: "numeric" }) });
  }
  return out;
}

export function Swimlanes({ agents, onStop }: { agents: LiveAgent[]; onStop: (a: LiveAgent) => void }) {
  const [hours, setHours] = useState("24");
  const [all, setAll] = useState(false);
  // In the address, so a reload or the back button returns to the same trace.
  const [picked, setPicked] = useParam("trace");
  const state = useLoad(() => tr<Timeline>("timeline", { hours: +hours }, () => sampleTimeline(+hours)), [hours], 15_000);
  const d = state.data;
  const found = d ? lanes(d, agents) : [];
  const key = (i: Item) => i.file || `pid${i.live?.pid}`;
  const pick = found.flatMap((l) => l.rows.flat()).find((i) => key(i) === picked) ?? null;
  const left = (t: number) => (d ? ((Math.max(d.from, Math.min(d.to, t)) - d.from) / (d.to - d.from)) * 100 : 0);
  return (
    <Card className="swim">
      <div className="swim-head">
        <b>Timeline</b>
        <span className="swim-legend faint"><span><i className="working" />Working</span><span><i className="needs_input" />Waiting for you</span><span><i className="idle" />Running, idle</span><span><i />Past</span></span>
        <Seg value={hours} onChange={setHours} options={RANGES} />
      </div>
      {!d && <p className="empty tr-pad">Reading your sessions…</p>}
      {d && found.length === 0 && <p className="empty tr-pad">No sessions in this time. Choose a longer range.</p>}
      {d && found.length > 0 && (
        <div className="swim-body">
          <div className="swim-axis"><span />
            <span className="swim-track">{ticks(d.from, d.to).map((t) => <span key={t.at} className="faint" style={{ left: `${left(t.at)}%` }}>{t.label}</span>)}</span>
          </div>
          {(all ? found : found.slice(0, LANES)).map((lane) => (
            <div className="swim-lane" key={lane.project}>
              <span className="swim-name">
                <b>{lane.project === "No folder" ? lane.project : <Go to={projectHref(lane.project)} title={`Sessions in ${lane.project}`}>{lane.project}</Go>}</b>
                {lane.running > 0 && <small className="faint">{lane.running} running</small>}
              </span>
              <span className="swim-track">
                {ticks(d.from, d.to).map((t) => <i key={t.at} className="swim-grid" style={{ left: `${left(t.at)}%` }} />)}
                {lane.rows.map((row, n) => (
                  <span className="swim-row" key={n}>
                    {row.map((i) => {
                      const start = left(i.first), width = Math.max(0.6, left(i.live ? d.to : i.last) - start);
                      const inside = (t: number) => Math.max(0, Math.min(100, ((left(t) - start) / width) * 100));
                      return (
                        <button type="button" key={key(i)} className={"swim-bar" + (i.live ? " live " + i.live.state : "") + (i.spans.length ? "" : " solid") + (key(i) === picked ? " on" : "")}
                          style={{ left: `${start}%`, width: `${width}%` }} onClick={() => setPicked(key(i))}
                          title={`${i.title}\n${i.live ? STATE[i.live.state] : i.outcome}, ${duration(i.last - i.first)}, ${money(i.cost)}`} aria-label={`${i.title}, ${i.live ? STATE[i.live.state] : i.outcome}`}>
                          {i.spans.map(([a, b]) => <i key={a} style={{ left: `${inside(a)}%`, width: `${Math.max(0, inside(b) - inside(a))}%` }} />)}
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
      <b>{STATE[live.state]}</b>
      <span>process {live.pid}</span><span>{Math.round(live.cpu)}% CPU</span><span>{bytes(live.rss)}</span><span>open {duration(live.elapsed)}</span>
      {live.git && <span>{live.git.summary} on {live.git.branch}</span>}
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
