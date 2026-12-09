import { Empty, Page, useLoad } from "../../kit";
import { call } from "../../api";
import { HBar, Histogram, LineChart, SERIES } from "./charts";
import { Foot, Panel, Tiles, kpiTile, meta, useDays, type Go } from "./common";
import { money, num, pct0, plural } from "./fmt";
import { contextSample } from "./samples";
import type { ContextData } from "./types";
import { AgentLink, ProjectLink, SessionLink } from "../../links";

const tok = (n: number) => (n >= 1e6 ? `${(n / 1e6).toFixed(1)}M` : n >= 1e3 ? `${Math.round(n / 1e3)}K` : String(Math.round(n)));

export default function Context(_: { go: Go }) {
  const [days, control] = useDays(7, [7, 14]);
  const state = useLoad(() => call<ContextData>("insights", "context", { days }, () => contextSample(days)), [days]);
  const m = meta("context");
  return (
    <Page title={m.title} subtitle={m.subtitle} state={state} actions={control}>
      {(d) => {
        if (d.sessions === 0) return <Empty title="No sessions in this range">Run an agent that keeps a trace, such as Claude Code, and its context use shows up here.</Empty>;
        const fmt: Record<string, (v: number) => string> = { peak: tok };
        return <>
          {!d.enough && <p className="faint">Not enough history in the period before to compare, so changes are hidden.</p>}
          <Tiles tiles={[...d.kpis.map((k) => kpiTile(k, (fmt[k.id] ?? num)(k.value), k.note)), { label: "Cache hit rate", value: d.cache_hit_pct === null ? "–" : pct0(d.cache_hit_pct), note: `saved about ${money(d.cache_saved)}` }]} />
          <div className="in-grid2">
            <Panel title="How full sessions get" note="peak context per session"><Histogram buckets={d.peak_histogram} label="Number of sessions by peak context size" /></Panel>
            <Panel title="Cache by agent" note="share of prompt read from cache">
              {d.cache.length === 0 ? <p className="dim">No cache data in this range.</p> : d.cache.map((c) => <HBar key={c.agent} label={<AgentLink name={c.name} id={c.agent} />} value={pct0(c.hit_pct)} fraction={c.hit_pct / 100} sub={`${tok(c.prompt_tokens)} prompt tokens, saved about ${money(c.saved)}`} />)}
            </Panel>
          </div>
          <Panel title="Biggest sessions" note="context size over the session">
            {d.curves.length === 0 ? <p className="dim">No long sessions in this range.</p> : <>
              <LineChart label="Context size over time for the biggest sessions" lines={d.curves.map((c, i) => ({ id: c.file, values: c.values, color: SERIES[i % SERIES.length] }))} yLabel={["Start of session to end", tok(Math.max(...d.curves.map((c) => c.peak)))]} />
              <ul className="in-legend">{d.curves.map((c, i) => <li key={c.file}><i style={{ background: SERIES[i % SERIES.length] }} /><SessionLink file={c.file}>{c.title}</SessionLink> <span className="faint"><ProjectLink name={c.project} /> · peak {tok(c.peak)}</span></li>)}</ul>
            </>}
          </Panel>
          <Panel title="Habits that cost you">
            {d.habits.length === 0 ? <p className="dim">Nothing stands out in this range.</p> :
              <div className="in-rows">{d.habits.map((h) => <div key={h.id} className="in-row" style={{ padding: "8px 0" }}><div className="grow"><b>{h.title}</b><span className="in-sub" style={{ whiteSpace: "normal" }}>{h.why}</span></div><div className="end mono">{plural(h.count, "time")}</div></div>)}</div>}
          </Panel>
          <Foot>Every reply re-sends the whole history. The cache makes the repeated part cheap, but only while it stays warm, about 5 minutes.</Foot>
        </>;
      }}
    </Page>
  );
}
