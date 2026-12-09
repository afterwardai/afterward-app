// Sessions: activity chart, filters, rows grouped by day, and the trace for the one you pick.
import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { Btn, Card, Drawer, Page, Seg, StatStrip, Tag, useLoad } from "../../kit";
import { ago, bytes, tokens } from "../../format";
import { clock, dayLabel, dayShortLabel, duration, int, money, startOfDay } from "./fmt";
import { tr } from "./api";
import { sampleHistory } from "./sample";
import { SearchBox, Sel, Toast, useDebounced } from "./parts";
import { TraceView } from "./Trace";
import { AgentLink, ProjectLink, agentId, useParam } from "../../links";
import { ToolLogo } from "../../brand";
import type { ChartDay, History, HistoryArgs, Note, SessionRow } from "./types";

const PAGE = 100;
const PERIODS = [{ id: "1", label: "24 hours" }, { id: "7", label: "7 days" }, { id: "30", label: "30 days" }, { id: "90", label: "90 days" }];
const PERIOD_KEY = "afterward.traces.period";
const storedPeriod = () => { const v = localStorage.getItem(PERIOD_KEY) ?? ""; return PERIODS.some((p) => p.id === v) ? Number(v) : 7; };

export function HistoryPage() {
  const [agent, setAgent] = useState("");
  const [query, setQuery] = useState("");
  const q = useDebounced(query, 350);
  const [mark, setMark] = useState("any");
  const [folder, setFolder] = useState(false);
  const [day, setDay] = useState<number | null>(null);
  const [period, setPeriodState] = useState(storedPeriod);
  const [pages, setPages] = useState(1);
  // The open trace and the project filter live in the address, so links from other screens land here.
  const [picked, setPicked] = useParam("session");
  const [project, setProject] = useParam("project");
  const [overlay, setOverlay] = useState<Record<string, Note>>({});
  const [gone, setGone] = useState<Set<string>>(new Set());
  const [toast, setToast] = useState<string | null>(null);
  const say = useCallback((t: string) => { setToast(t); window.setTimeout(() => setToast((x) => (x === t ? null : x)), 4000) }, []);
  const setPeriod = (p: number) => { localStorage.setItem(PERIOD_KEY, String(p)); setPeriodState(p) };
  const reset = <T,>(set: (v: T) => void) => (v: T) => { setPages(1); set(v) };

  const args: HistoryArgs = { agent, query: q, mark, folder_deleted: folder, day, period, limit: PAGE * pages, project: project ?? "" };
  const state = useLoad(() => tr<History>("history", args, () => sampleHistory(args)), [agent, q, mark, folder, day, period, pages, project], 20_000);
  const searching = query !== q || (state.loading && !!q);

  const rows = useMemo(() => (state.data?.rows ?? []).filter((r) => !gone.has(r.id)).map((r) => (overlay[r.id] ? { ...r, note: overlay[r.id] } : r)), [state.data, overlay, gone]);
  // A linked session can be older than the loaded page, or filtered out: ask for it by itself.
  const listed = rows.find((r) => r.id === picked) ?? null;
  const [linked, setLinked] = useState<SessionRow | null>(null);
  const missing = !!picked && !listed && !gone.has(picked) && !!state.data;
  useEffect(() => {
    if (!missing || !picked) return;
    let on = true;
    const one: HistoryArgs = { agent: "", query: "", mark: "any", folder_deleted: false, day: null, period, limit: 1, session: picked };
    tr<History>("history", one, () => sampleHistory(one)).then((r) => { if (!on) return; if (r.data.rows[0]) setLinked(r.data.rows[0]); else { setPicked(null); say("That session's log is no longer on this Mac.") } }).catch((e) => on && say(String(e)));
    return () => { on = false };
  }, [missing, picked, period, say, setPicked]);
  const found = listed ?? (linked && linked.id === picked ? linked : null);
  const pick = found && overlay[found.id] ? { ...found, note: overlay[found.id] } : found;

  const groups = useMemo(() => {
    const out: { key: number; label: string; rows: SessionRow[] }[] = [];
    for (const r of rows) {
      const k = startOfDay(new Date(r.last));
      if (!out.length || out[out.length - 1].key !== k) out.push({ key: k, label: dayLabel(r.last), rows: [] });
      out[out.length - 1].rows.push(r);
    }
    return out;
  }, [rows]);

  // Reading down the list with the keyboard: arrows move focus between rows, Enter opens one.
  const tbody = useRef<HTMLTableSectionElement>(null);
  const onKey = (e: KeyboardEvent) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    const els = [...(tbody.current?.querySelectorAll<HTMLElement>("tr[data-row]") ?? [])];
    const i = els.indexOf(document.activeElement as HTMLElement); if (i < 0) return;
    e.preventDefault(); els[Math.min(Math.max(i + (e.key === "ArrowDown" ? 1 : -1), 0), els.length - 1)]?.focus();
  };

  return (
    <Page title="Sessions" subtitle="Every agent session on this Mac, searchable" state={state}
      actions={<><Btn icon="refresh" onClick={state.reload}>Reload</Btn><Btn icon="export" onClick={() => tr<{ path: string; count: number }>("export_good_runs", {}, () => ({ path: "~/Downloads/good-runs.jsonl", count: 1 })).then((r) => say(`Saved ${r.data.count} good run${r.data.count === 1 ? "" : "s"} to ${r.data.path}`)).catch((e) => say(String(e)))}>Export good runs</Btn></>}>
      {(h) => (
        <>
          <Metrics h={h} period={period} setPeriod={setPeriod} agent={agent} />
          <Card pad className="tr-activity">
            <div className="tr-activity-h">
              <span><b>{int(h.total)}</b> <span className="dim">sessions, {int(h.chart.reduce((s, d) => s + d.counts.reduce((a, c) => a + c, 0), 0))} in 60 days</span></span>
              <span className="tr-legend">{h.agents.map((a, i) => <span key={a}><i className={"ag" + i} /><AgentLink name={a} size={12} /></span>)}</span>
            </div>
            <Activity chart={h.chart} agents={h.agents} selected={day} onPick={reset(setDay)} />
          </Card>
          <div className="tr-filters wrap">
            <SearchBox value={query} onChange={(v) => { setPages(1); setQuery(v) }} placeholder="Search titles, or text inside conversations" busy={searching} width={340} />
            <Seg value={agent} onChange={reset(setAgent)} options={[{ id: "", label: "All agents" }, ...h.agents.map((a) => ({ id: a, label: a, lead: <ToolLogo id={agentId(a) ?? ""} name={a} size={13} /> }))]} />
            <Sel label="Your marks" value={mark} onChange={reset(setMark)} options={[{ id: "any", label: "Any mark" }, { id: "starred", label: "Starred" }, { id: "good", label: "Good runs" }, { id: "bad", label: "Bad runs" }, { id: "tagged", label: "Tagged" }]} />
            {project && <button className="tr-chip on" title="Show every project again" onClick={() => { setPages(1); setProject(null) }}>{project} ×</button>}
            <label className="tr-check"><input type="checkbox" checked={folder} onChange={(e) => reset(setFolder)(e.target.checked)} />Folder deleted</label>
            {day !== null && <button className="tr-chip on" title="Show every day again" onClick={() => reset(setDay)(null)}>{dayShortLabel(h.chart[day].day)} ×</button>}
            <span className="grow" /><span className="faint">{int(h.shown)} shown · {bytes(h.bytes)}</span>
          </div>
          <Card>
            {rows.length === 0 ? <div className="empty tr-pad">{h.total === 0 ? "No agent sessions found yet. Start Claude Code, Codex, Pi or OpenCode and its sessions appear here."
              : project ? <>No session from the last 90 days ran in {project}. <Btn onClick={() => setProject(null)}>Show all projects</Btn></>
              : "No sessions match. Clear a filter or change the search."}</div> : (
              <div className="tbl-wrap"><table className="tbl tr-sessions" onKeyDown={onKey}>
                <thead><tr><th style={{ width: 64 }}>Started</th><th>Title</th><th style={{ width: 90 }}>Agent</th><th style={{ width: 96 }}>Outcome</th><th className="right" style={{ width: 70 }}>Cost</th><th className="right" style={{ width: 96 }}>Updated</th></tr></thead>
                <tbody ref={tbody}>{groups.map((g) => (
                  <GroupRows key={g.key} label={g.label} rows={g.rows} picked={picked} onPick={setPicked} />))}</tbody>
              </table></div>
            )}
            {h.has_more && <div className="tr-more"><Btn onClick={() => setPages(pages + 1)}>Show the next {PAGE}</Btn></div>}
            {!h.has_more && h.shown > PAGE && <p className="faint tr-more">All {int(h.shown)} sessions are loaded.</p>}
          </Card>
          <Drawer open={!!pick} onClose={() => setPicked(null)} title="Trace">
            <div className="tr-drawer-marker" />
            {pick && <TraceView key={pick.id} row={pick} others={rows} toast={say}
              onNote={(id, n) => setOverlay((o) => ({ ...o, [id]: n }))} onTrashed={() => { setGone((g) => new Set(g).add(pick.id)); setPicked(null); state.reload() }} />}
          </Drawer>
          <Toast text={toast} />
        </>
      )}
    </Page>
  );
}

function GroupRows({ label, rows, picked, onPick }: { label: string; rows: SessionRow[]; picked: string | null; onPick: (id: string) => void }) {
  return (
    <>
      <tr className="tr-day"><th colSpan={6} scope="colgroup">{label} <span className="faint">{rows.length}</span></th></tr>
      {rows.map((r) => (
        <tr key={r.id} data-row tabIndex={0} className={"click" + (picked === r.id ? " on" : "")} aria-selected={picked === r.id}
          onClick={() => onPick(r.id)} onKeyDown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); onPick(r.id) } }}>
          <td className="dim">{clock(r.first)}</td>
          <td><span className="tr-title2"><b title={r.title}>{r.title}</b>{r.note.starred && <span className="tr-mark" title="Starred">★</span>}{r.note.verdict !== 0 && <span className={"tr-mark " + (r.note.verdict > 0 ? "ok" : "bad")} title={r.note.verdict > 0 ? "Good run" : "Bad run"}>{r.note.verdict > 0 ? "good" : "bad"}</span>}</span>
            <small className="faint"><ProjectLink name={r.project} />{!r.folder_exists && <> <Tag>Folder deleted</Tag></>}{r.trace && r.trace.tool_errors > 0 && <> · <span className="warn">{r.trace.tool_errors} failed</span></>}{r.trace && r.trace.loops > 0 && <> · <span className="warn">looped</span></>}</small></td>
          <td><AgentLink name={r.agent} /></td>
          <td><Tag tone={r.outcome.tone === "gray" ? undefined : r.outcome.tone as "blue" | "green" | "amber"}>{r.outcome.label}</Tag></td>
          <td className="right">{money(r.cost)}</td>
          <td className="right dim">{ago(r.last)}</td>
        </tr>
      ))}
    </>
  );
}

// MARK: the numbers for the period

function Metrics({ h, period, setPeriod, agent }: { h: History; period: number; setPeriod: (p: number) => void; agent: string }) {
  const s = h.stats, label = PERIODS.find((p) => p.id === String(period))?.label ?? "";
  const claude = !agent || agent === "Claude" || agent === "OpenCode";
  return (
    <div className="tr-metrics">
      <div className="tr-metrics-h"><b>Last {label}{agent ? `, ${agent}` : ""}</b><Seg value={String(period)} onChange={(v) => setPeriod(Number(v))} options={PERIODS} /></div>
      <div className="tr-strip"><StatStrip stats={[
        { label: "Sessions", value: int(s.sessions), note: s.active_seconds > 0 && s.sessions ? `${duration(s.active_seconds / s.sessions)} average` : undefined, series: s.series.sessions },
        { label: "Tokens", value: tokens(s.tokens), note: `${tokens(s.output)} written`, series: s.series.tokens },
        { label: "Spend", value: money(s.cost), note: s.merged_prs ? `${money(s.cost_per_merged)} per merged PR` : `${money(s.avg_cost)} a session`, series: s.series.cost },
        { label: "Time working", value: claude ? duration(s.active_seconds) : "–", note: claude ? "agents at work" : "Claude Code and OpenCode only", series: s.series.active },
        { label: "Tool calls", value: claude ? int(s.tool_calls) : "–", note: claude ? `${int(s.edits)} edits` : undefined, series: s.series.tool_calls },
        { label: "Failed steps", value: claude && s.tool_calls > 0 ? `${Math.round(s.fail_rate * 100)}%` : "–", note: s.loops > 0 ? `${s.loops} loop${s.loops === 1 ? "" : "s"}` : "no loops", series: s.series.errors },
      ]} /></div>
    </div>
  );
}

// MARK: sessions per day

function Activity({ chart, agents, selected, onPick }: { chart: ChartDay[]; agents: string[]; selected: number | null; onPick: (d: number | null) => void }) {
  const totals = chart.map((d) => d.counts.reduce((a, c) => a + c, 0));
  const peak = Math.max(...totals, 1);
  const [hover, setHover] = useState<number | null>(null);
  useEffect(() => setHover(null), [chart]);
  const focus = hover ?? selected;
  return (
    <div className="tr-chart" role="group" aria-label="Sessions per day for the last 60 days. Choose a day to show only its sessions.">
      <div className="tr-bars" onMouseLeave={() => setHover(null)}>
        <span className="tr-peak faint">{peak}</span>
        {chart.map((d, i) => (
          <button key={d.day} className={"tr-col" + (selected === i ? " sel" : "") + (focus !== null && focus !== i ? " dim" : "")} aria-pressed={selected === i}
            aria-label={`${dayShortLabel(d.day)}: ${totals[i]} sessions`} onClick={() => onPick(selected === i ? null : i)} onMouseEnter={() => setHover(i)} onFocus={() => setHover(i)} onBlur={() => setHover(null)}>
            {totals[i] === 0 ? <i className="none" /> : [...d.counts.keys()].reverse().map((s) => d.counts[s] > 0 && <i key={s} className={"ag" + s} style={{ height: `${Math.max(4, (d.counts[s] / peak) * 100)}%` }} />)}
          </button>
        ))}
        {hover !== null && chart[hover] && (
          <div className="tr-tip" style={{ left: `clamp(0px, calc(${(hover + 0.5) / chart.length * 100}% - 75px), calc(100% - 150px))` }} role="status">
            <b>{dayShortLabel(chart[hover].day)}</b>
            {agents.map((a, s) => <span key={a}><i className={"ag" + s} />{a}<em>{chart[hover].counts[s] ?? 0}</em></span>)}
            <small className="faint">{totals[hover] === 0 ? "No sessions" : selected === hover ? "Click to show all days" : "Click to show only this day"}</small>
          </div>
        )}
      </div>
      <div className="tr-axis faint"><span>{dayShortLabel(chart[0].day)}</span><span>{dayShortLabel(chart[Math.floor(chart.length / 2)].day)}</span><span>Today</span></div>
    </div>
  );
}
