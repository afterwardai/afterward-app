import { Ico, iconFor } from "../../icons";
import { Card, Empty, Page, Table, type Col, useLoad } from "../../kit";
import { call } from "../../api";
import { Histogram, LineChart, Split } from "./charts";
import { Foot, Panel, Tiles, kpiTile, meta, useDays, type Go } from "./common";
import { dur, num, plural, shortDate } from "./fmt";
import { speedSample } from "./samples";
import type { Compare, SpeedData } from "./types";
import { ProjectLink, SessionLink } from "../../links";

const PHASE_COLOR: Record<string, string> = { thinking: "var(--c3)", writing: "var(--c1)", tools: "var(--c2)", waiting: "var(--c-other)" };

export default function Speed(_: { go: Go }) {
  const [days, control] = useDays(7, [7, 14]);
  const state = useLoad(() => call<SpeedData>("insights", "speed", { days }, () => speedSample(days)), [days]);
  const m = meta("speed");
  return (
    <Page title={m.title} subtitle={m.subtitle} state={state} actions={control}>
      {(d) => {
        if (d.sessions === 0) return <Empty title="No sessions in this range">Run an agent that keeps a trace, such as Claude Code, and its timing shows up here.</Empty>;
        const fmtKpi: Record<string, (v: number) => string> = { first_edit: dur, turn: dur, session: dur, speed: (v) => `${num(v)} tokens/s`, prompts: (v) => num(v) };
        const waitShare = d.phases.find((p) => p.id === "waiting")?.share ?? 0;
        const cols: Col<Compare>[] = [
          { id: "label", label: "Measure", render: (r) => <b>{r.label}</b> },
          { id: "now", label: `Last ${d.days} days`, align: "right", render: (r) => dur(r.now) },
          { id: "prev", label: "Before", align: "right", render: (r) => (r.prev === null ? "–" : dur(r.prev)) },
          { id: "change", label: "Change", align: "right", render: (r) => (r.change === null ? "–" : <span className={`in-delta ${r.good === null ? "" : r.good ? "good" : "bad"}`}>{r.change > 0 ? "+" : ""}{num(r.change)}%</span>) },
        ];
        return <>
          <p className="in-lede">Across {plural(d.sessions, "session")}, a typical turn takes {dur(d.turn_p50)} and the slowest 5% take {dur(d.turn_p95)}. {waitShare > 0.05 ? `${num(waitShare * 100)}% of the time was spent waiting on you.` : ""}</p>
          {!d.enough && <p className="faint">Not enough history in the period before to compare, so changes are hidden.</p>}
          <Tiles tiles={d.kpis.map((k) => kpiTile(k, (fmtKpi[k.id] ?? num)(k.value)))} />
          <Card>
            <div className="ch"><b className="with-ico"><Ico name={iconFor("Where the time goes")} />Where the time goes</b><span className="faint">{dur(d.total_seconds)} in total</span></div>
            <div className="in-body">
              <Split label="Share of time by phase" parts={d.phases.map((p) => ({ id: p.id, share: p.share, color: PHASE_COLOR[p.id] ?? "var(--c-other)" }))} />
              <div className="in-pills" style={{ marginTop: 10 }}>{d.phases.map((p) => <span key={p.id} className="dim"><i className="in-dot" style={{ background: PHASE_COLOR[p.id] }} />{p.label} {dur(p.seconds)} ({num(p.share * 100)}%)</span>)}</div>
            </div>
          </Card>
          <div className="in-grid2">
            <Panel title="How long turns take" note={`${num(d.turns)} turns`}><Histogram buckets={d.histogram} label="Number of turns by duration" /></Panel>
            <Panel title="Turn time per day" note="median">
              {d.kpis.find((k) => k.id === "turn")?.series?.some((v) => v > 0)
                ? <LineChart label="Median turn time per day" lines={[{ id: "turn", values: d.kpis.find((k) => k.id === "turn")!.series!, color: "var(--ink-spark)" }]} yLabel={[`${shortDate(d.dates[0])} to ${shortDate(d.dates[d.dates.length - 1])}`, dur(Math.max(...d.kpis.find((k) => k.id === "turn")!.series!))]} />
                : <p className="dim">Not enough turns to draw a line.</p>}
            </Panel>
          </div>
          <Card><div className="ch"><b className="with-ico"><Ico name={iconFor("Against the period before")} />Against the period before</b><span className="faint">{d.prev_sessions} earlier sessions</span></div><Table cols={cols} rows={d.compare} rowKey={(r) => r.label} /></Card>
          <Panel title="Slowest prompts" note="by total time">
            {d.slowest.length === 0 ? <p className="dim">Nothing slow in this range.</p> :
              <div className="in-rows">{d.slowest.map((s, i) => <div key={i} className="in-row" style={{ padding: "8px 0" }}><div className="grow" style={{ minWidth: 0 }}><b><SessionLink file={s.file}>{s.text}</SessionLink></b><span className="in-sub"><ProjectLink name={s.project} /> · {plural(s.turns, "turn")}</span></div><div className="end mono">{dur(s.seconds)}</div></div>)}</div>}
          </Panel>
          <Foot>Turn time counts the gaps between actions, with any pause over 5 minutes treated as you stepping away.</Foot>
        </>;
      }}
    </Page>
  );
}
