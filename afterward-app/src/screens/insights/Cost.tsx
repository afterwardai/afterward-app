import { Ico, iconFor } from "../../icons";
import { useState } from "react";
import { Btn, Card, Empty, Page, Seg, Table, type Col, useLoad } from "../../kit";
import { call } from "../../api";
import { Legend, Meter, Split, StackedBars, HBar, agentColor, familyColor } from "./charts";
import { Foot, Panel, Tiles, download, meta, useDays, type Go } from "./common";
import { money, money0, num, pct0, plural, shortDate } from "./fmt";
import { costSample, csvSample } from "./samples";
import type { CostData, CsvExport, ModelRow } from "./types";
import { AgentLink, ProjectLink, SessionLink } from "../../links";
import { ToolLogo } from "../../brand";
import { useScope } from "../../scope";

const BUDGET_KEY = "afterward.budget.daily";
const readBudget = () => { const v = Number(localStorage.getItem(BUDGET_KEY)); return v > 0 ? v : null; };
const when = (iso: string) => new Date(iso).toLocaleDateString(undefined, { month: "short", day: "numeric" });

export default function Cost({ go }: { go: Go }) {
  const [days, daysControl] = useDays(30, [7, 30, 90]);
  const [scope, setScope] = useScope();
  const agent = scope || "all";
  const setAgent = (v: string) => setScope(v === "all" ? "" : v);
  const state = useLoad(() => call<CostData>("insights", "cost", { days, agent: agent === "all" ? null : agent }, () => costSample(days, agent === "all" ? null : agent)), [days, agent]);
  const [busy, setBusy] = useState(false);
  const m = meta("cost");

  const exportCsv = async () => {
    setBusy(true);
    try { const r = await call<CsvExport>("insights", "cost_csv", { days, agent: agent === "all" ? null : agent }, () => csvSample(days)); download(r.data.filename, r.data.csv); } finally { setBusy(false); }
  };
  const agents = state.data?.agents ?? [];
  const budget = readBudget();

  return (
    <Page title={m.title} subtitle={m.subtitle} state={state}
      actions={<>{daysControl}<Btn icon="export" onClick={exportCsv} disabled={busy || !state.data?.has_usage} title="Download a CSV of per day, agent, model and project">Export CSV</Btn></>}>
      {(d) => {
        if (!d.has_usage) return <Empty title="No usage found">Run Claude Code, Codex, OpenCode or another supported agent and its sessions show up here. Afterward reads the logs the agents already keep.</Empty>;
        const series = d.agents.filter((a) => d.daily.some((x) => (x.by_agent[a.id] ?? 0) > 0)).map((a) => ({ id: a.id, label: a.name, color: agentColor(a.id) }));
        const todayPct = budget ? d.today / budget : null;
        const totalParts = d.parts.input + d.parts.output + d.parts.cache_read + d.parts.cache_write || 1;
        const partRows = [
          { id: "cache_read", label: "Reading cached context", v: d.parts.cache_read, c: "var(--c3)" }, { id: "cache_write", label: "Writing to the cache", v: d.parts.cache_write, c: "var(--c4)" },
          { id: "output", label: "Output the model wrote", v: d.parts.output, c: "var(--c1)" }, { id: "input", label: "New input", v: d.parts.input, c: "var(--c2)" },
        ];
        const maxProject = Math.max(...d.projects.map((p) => p.cost), 1e-9);
        const cols: Col<ModelRow>[] = [
          { id: "model", label: "Model", render: (r) => <><b>{r.label}</b><span className="in-sub"><AgentLink name={r.agent_name} id={r.agent} size={12} /></span></>, sort: (a, b) => a.label.localeCompare(b.label) },
          { id: "sessions", label: "Sessions", align: "right", render: (r) => num(r.sessions), sort: (a, b) => a.sessions - b.sessions },
          { id: "tokens", label: "Tokens", align: "right", render: (r) => num(r.tokens), sort: (a, b) => a.tokens - b.tokens },
          { id: "cost", label: "Cost", align: "right", render: (r) => <b>{money(r.cost)}</b>, sort: (a, b) => a.cost - b.cost },
        ];
        return <>
          {agents.length > 1 && <Seg value={agent} onChange={setAgent} options={[{ id: "all", label: "All agents" }, ...agents.map((a) => ({ id: a.id, label: a.name, lead: <ToolLogo id={a.id} name={a.name} size={13} /> }))]} />}
          <Card><div className="in-hero">
            <span className="faint">Spent today</span>
            <div className="big"><b>{money(d.today)}</b><span>{d.yesterday > 0 ? `${money(d.yesterday)} yesterday` : "nothing yesterday"}</span></div>
            {budget && todayPct !== null
              ? <><Meter value={Math.min(todayPct, 1)} label="Spent today against your daily budget" /><span className="dim">{pct0(todayPct * 100)} of your {money0(budget)} daily budget{todayPct > 1 ? ", over by " + money(d.today - budget) : ""}.</span></>
              : <span className="dim">No daily budget set. <button className="in-link" onClick={() => go("agents", "budgets")}>Set a budget</button></span>}
          </div></Card>
          <Tiles tiles={[
            { label: `Last ${d.days} days`, value: money(d.total), note: `${plural(d.sessions, "session")}` },
            { label: "This month so far", value: money(d.month_to_date), note: `on pace for ${money(d.projected_month)}` },
            { label: "Cache hit rate", value: d.cache_rate === null ? "–" : pct0(d.cache_rate), note: `saved about ${money(d.cache_saved)}` },
            { label: "Tokens", value: num(d.tokens), series: d.daily.map((x) => x.tokens) },
          ]} />
          <Panel title="Cost per day" note={`${shortDate(d.daily[0].date)} to ${shortDate(d.daily[d.daily.length - 1].date)}`}>
            <StackedBars label="Estimated cost per day, stacked by agent" values={d.daily.map((x) => series.map((s) => x.by_agent[s.id] ?? 0))} labels={d.daily.map((x) => shortDate(x.date))} series={series} format={money} />
            <Legend items={series} />
          </Panel>
          <div className="in-grid2">
            <Panel title="Where the money goes" note="by kind of token">
              <Split label="Share of cost by kind of token" parts={partRows.map((p) => ({ id: p.id, share: p.v / totalParts, color: p.c }))} />
              <div className="in-rows">{partRows.map((p) => <div key={p.id} className="in-between" style={{ padding: "6px 0" }}><span><i className="in-dot" style={{ background: p.c }} />{p.label}</span><span className="mono">{money(p.v)} <span className="faint">{pct0((p.v / totalParts) * 100)}</span></span></div>)}</div>
            </Panel>
            <Panel title="By model family" note="share of cost">
              {d.families.map((f) => <HBar key={f.name} label={f.name} value={money(f.cost)} fraction={f.cost / (d.total || 1)} color={familyColor(f.name)} />)}
            </Panel>
          </div>
          <Card><div className="ch"><b className="with-ico"><Ico name={iconFor("Models")} />Models</b><span className="faint">{plural(d.models.length, "model")}</span></div>
            <Table cols={cols} rows={d.models} rowKey={(r) => r.id} empty="No model usage in this range." /></Card>
          <div className="in-grid2">
            <Panel title="Projects" note="top by cost">
              {d.projects.length === 0 ? <p className="dim">No project names found in these sessions.</p> : d.projects.slice(0, 8).map((p) => <HBar key={p.name} label={<ProjectLink name={p.name} />} value={money(p.cost)} fraction={p.cost / maxProject} />)}
            </Panel>
            <Panel title="Costliest sessions">
              <div className="in-rows">{d.top_sessions.map((s, i) => <div key={i} className="in-row" style={{ padding: "8px 0" }}><div className="grow" style={{ minWidth: 0 }}><b><SessionLink file={s.file}>{s.title}</SessionLink></b><span className="in-sub"><AgentLink name={s.agent_name} id={s.agent} size={12} /> · <ProjectLink name={s.project} /> · {when(s.last)}</span></div><div className="end mono">{money(s.cost)}</div></div>)}</div>
            </Panel>
          </div>
          {d.codex && <Panel title="Codex limits" note="from your latest Codex session">
            <div className="in-meters">
              <div><div className="in-between"><span>5-hour window</span><span className="mono">{pct0(d.codex.primary_pct)}</span></div><Meter value={d.codex.primary_pct / 100} label="Codex 5-hour limit used" /><small className="faint">Resets {new Date(d.codex.primary_resets).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}</small></div>
              <div><div className="in-between"><span>Weekly</span><span className="mono">{pct0(d.codex.weekly_pct)}</span></div><Meter value={d.codex.weekly_pct / 100} label="Codex weekly limit used" /><small className="faint">Resets {when(d.codex.weekly_resets)}</small></div>
            </div></Panel>}
          <Foot>Estimates use public API list prices per million tokens, not your invoice. Subscriptions bill differently, so read this as the value of what you used.</Foot>
        </>;
      }}
    </Page>
  );
}
