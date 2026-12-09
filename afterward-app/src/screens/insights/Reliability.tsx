import { Ico, iconFor } from "../../icons";
import { Empty, Page, Table, type Col, useLoad, Card } from "../../kit";
import { call } from "../../api";
import { Legend, SERIES, StackedBars } from "./charts";
import { Foot, Panel, Tiles, kpiTile, meta, useDays, type Go } from "./common";
import { num, pct0, plural, shortDate } from "./fmt";
import { reliabilitySample } from "./samples";
import type { ReliabilityData } from "./types";
import { SessionLink } from "../../links";

type Cmd = ReliabilityData["commands"][number];

export default function Reliability(_: { go: Go }) {
  const [days, control] = useDays(7, [7, 14]);
  const state = useLoad(() => call<ReliabilityData>("insights", "reliability", { days }, () => reliabilitySample(days)), [days]);
  const m = meta("reliability");
  return (
    <Page title={m.title} subtitle={m.subtitle} state={state} actions={control}>
      {(d) => {
        if (d.sessions === 0) return <Empty title="No sessions in this range">Run an agent that keeps a trace, such as Claude Code, and its failures show up here.</Empty>;
        const fmt: Record<string, (v: number) => string> = { failed: (v) => `${(v * 100).toFixed(1)}%` };
        const series = d.kinds.map((k, i) => ({ id: k, label: k, color: SERIES[i] }));
        const cols: Col<Cmd>[] = [
          { id: "command", label: "Command", render: (r) => <b className="mono">{r.command}</b>, sort: (a, b) => a.command.localeCompare(b.command) },
          { id: "runs", label: "Runs", align: "right", render: (r) => num(r.runs), sort: (a, b) => a.runs - b.runs },
          { id: "fail", label: "Fail rate", align: "right", render: (r) => <b>{pct0(r.fail_pct)}</b>, sort: (a, b) => a.fail_pct - b.fail_pct },
        ];
        return <>
          {!d.enough && <p className="faint">Not enough history in the period before to compare, so changes are hidden.</p>}
          <Tiles tiles={d.kpis.map((k) => kpiTile(k, (fmt[k.id] ?? num)(k.value), k.note))} />
          <Panel title="What failed, per day" note={`${shortDate(d.dates[0])} to ${shortDate(d.dates[d.dates.length - 1])}`}>
            <StackedBars label="Failures per day by kind" values={d.per_day} labels={d.dates.map(shortDate)} series={series} format={(n) => num(n)} />
            <Legend items={series.map((s, i) => ({ ...s, label: `${s.label} (${num(d.totals[i] ?? 0)})` }))} />
          </Panel>
          <div className="in-grid2">
            <Panel title="Loops" note="the same thing tried again and again">
              {d.loops.length === 0 ? <p className="dim">No loops caught in this range.</p> :
                <div className="in-rows">{d.loops.map((l, i) => <div key={i} className="in-row" style={{ padding: "8px 0" }}><div className="grow" style={{ minWidth: 0 }}><b>{l.what}</b><span className="in-sub mono">{l.detail}</span><span className="in-sub"><SessionLink file={l.file}>{l.session}</SessionLink></span></div><div className="end mono">{plural(l.count, "time")}</div></div>)}</div>}
            </Panel>
            <Card><div className="ch"><b className="with-ico"><Ico name={iconFor("Commands that fail")} />Commands that fail</b><span className="faint">at least 5 runs</span></div>
              <Table cols={cols} rows={d.commands} rowKey={(r) => r.command} empty="No command fails often enough to list." /></Card>
          </div>
          <Foot>A loop is a failing command run 3 or more times in a row, or the same file edited 6 or more times in a row. Fixing a command that fails often helps every future session.</Foot>
        </>;
      }}
    </Page>
  );
}
