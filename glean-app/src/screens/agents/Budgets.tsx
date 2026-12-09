// Spend against your limits, then where the money went. Costs are estimates at public API list prices.
import { useState } from "react";
import { Bar, Btn, Card, CardHead, Confirm, Page, Seg, Tag, useLoad } from "../../kit";
import { Ico } from "../../icons";
import { PlanMeters, samplePlans, type LimitStatus } from "../../limits";
import { call } from "../../api";
import { ago } from "../../format";
import { shortDate } from "../insights/fmt";
import "../insights/style.css";
import { loadBudgets, sampleBudgets, type BudgetsPage } from "./data";
import { AgentLink, Go, href, ProjectLink, SessionLink } from "../../links";
import { agentColor, HBar, Legend, StackedBars } from "../insights/charts";
import { costSample } from "../insights/samples";
import type { CostData } from "../insights/types";
import { money, suggest, typicalDay } from "./spend";

const loadCost = (days: number) => call<CostData>("insights", "cost", { days, agent: null }, () => costSample(days, null));
const tone = (f: number) => (f >= 1 ? "red" as const : f > 0.8 ? "amber" as const : undefined);

export function Budgets() {
  const state = useLoad(() => loadBudgets(), [], 60_000);
  const month = useLoad(() => loadCost(30), [], 120_000);
  return <Page title="Budgets" subtitle="Spend against your limits, and where it went" state={state}>{(d) => <Body d={d} cost={month.data} reload={state.reload} />}</Page>;
}

function Body({ d, cost, reload }: { d: BudgetsPage; cost: CostData | null; reload: () => void }) {
  const [err, setErr] = useState<string | null>(null);
  const [limits, setLimits] = useState<Partial<BudgetsPage["limits"]> & Record<string, number>>({});
  const save = async (scope: string, amount: number, id?: string) => {
    try {
      const r = await call("agents", "set_budget", { scope, amount, id }, () => sampleBudgets());
      // The browser preview has no core to remember a limit, so the page remembers it.
      if (r.sample) setLimits((l) => ({ ...l, [id ?? scope]: amount }));
      setErr(null); reload();
    } catch (e) { setErr(String(e)); }
  };
  const daily = limits.daily ?? d.limits.daily, weekly = limits.weekly ?? d.limits.weekly;
  const typical = cost ? typicalDay(cost.daily.map((x) => x.cost)) : 0;
  return (
    <>
      {err && <div className="sample" role="alert">{err}</div>}
      <div className="bg-cards">
        <Limit title="Today" spent={d.spend.today} value={daily} max={d.caps.daily} hint={typical ? suggest(typical) : 0}
          note={typical ? `A typical day is ${money(typical)}` : "Not enough history yet"} onSave={(v) => save("daily", v)} />
        <Limit title="Last 7 days" spent={d.spend.week} value={weekly} max={d.caps.weekly} hint={typical ? suggest(typical * 7) : 0}
          note={cost && d.spend.week != null ? `${money(d.spend.week / 7)} a day on average` : ""} onSave={(v) => save("weekly", v)} />
        <Card pad className="bg-card">
          <span className="dim with-ico"><Ico name="spend" size={14} />This month</span>
          <div className="ag-big"><span className="fig">{cost ? money(cost.month_to_date) : "…"}</span></div>
          <span className="dim">{cost ? `On pace for ${money(cost.projected_month)}` : "Reading your logs"}</span>
          <div className="ag-limit"><Go to={href("insights", "cost")}>Cost by model and token type</Go></div>
        </Card>
      </div>
      {cost && <Daily cost={cost} limit={daily} />}
      <PlanLimits />
      <Where />
      <Agents d={d} limits={limits} save={save} />
      <p className="dim">{d.note} A bar turns amber at 80% and red at the limit, and you get a notification. Costs are estimates at public API list prices, read from your session logs, so a flat-rate plan is billed differently.</p>
    </>
  );
}

function Limit({ title, spent, value, max, hint, note, onSave }: { title: string; spent: number | null; value: number; max: number; hint: number; note: string; onSave: (v: number) => void }) {
  const f = value > 0 && spent != null ? spent / value : 0;
  return (
    <Card pad className="bg-card">
      <span className="dim with-ico"><Ico name="spend" size={14} />{title}{f >= 1 && <Tag tone="red">Over limit</Tag>}</span>
      <div className="ag-big"><span className="fig">{spent == null ? "—" : money(spent)}</span>{value > 0 && <span className="dim">of {money(value)}</span>}</div>
      {value > 0 && <Bar value={Math.min(f, 1)} tone={tone(f)} />}
      <span className="dim">{value > 0 && spent != null ? (f >= 1 ? `${money(spent - value)} over. ` : `${money(value - spent)} left. `) : ""}{note}</span>
      <div className="ag-limit"><Edit label={`${title} limit`} value={value} max={max} hint={hint} onSave={onSave} /></div>
    </Card>
  );
}

/** A limit you type. Closed it is one or two buttons; open it saves on Enter and closes on Escape. */
function Edit({ label, value, max, hint, onSave }: { label: string; value: number; max: number; hint?: number; onSave: (v: number) => void }) {
  const [text, setText] = useState<string | null>(null);
  if (text === null) return (
    <span className="bg-edit">
      <Btn title={`${value > 0 ? "Change" : "Set"} ${label}`} onClick={() => setText(value > 0 ? String(value) : hint ? String(hint) : "")}>{value > 0 ? "Change limit" : "Set limit"}</Btn>
      {value === 0 && !!hint && <Btn title="A quarter above what is usual for you" onClick={() => onSave(hint)}>Use {money(hint)}</Btn>}
    </span>
  );
  const done = (n: number) => { setText(null); const c = Math.min(max, Math.max(0, Math.round(n * 100) / 100)); if (c !== value) onSave(c); };
  return (
    <form className="bg-edit" onSubmit={(e) => { e.preventDefault(); done(Number(text) || 0); }}>
      <span className="faint">$</span>
      <input autoFocus inputMode="decimal" aria-label={label} value={text} onChange={(e) => setText(e.target.value.replace(/[^0-9.]/g, ""))} onKeyDown={(e) => e.key === "Escape" && setText(null)} />
      <button type="submit" className="btn primary">Save</button>
      {value > 0 ? <Btn onClick={() => done(0)}>Turn off</Btn> : <Btn onClick={() => setText(null)}>Cancel</Btn>}
    </form>
  );
}

function Daily({ cost, limit }: { cost: CostData; limit: number }) {
  const ids = [...new Set(cost.daily.flatMap((x) => Object.keys(x.by_agent).filter((k) => x.by_agent[k] > 0)))];
  const series = ids.map((id) => ({ id, label: cost.agents.find((a) => a.id === id)?.name ?? id, color: agentColor(id) }));
  const over = limit > 0 ? cost.daily.filter((x) => x.cost > limit).length : 0;
  return (
    <Card pad>
      <div className="bg-head"><b>Each day, last 30 days</b>
        <span className="dim">{limit > 0 ? (over ? `Over the daily limit on ${over} ${over === 1 ? "day" : "days"}` : "Within the daily limit every day") : "Set a daily limit to see it on the chart"}</span></div>
      <StackedBars label="Estimated cost per day for the last 30 days" values={cost.daily.map((x) => series.map((s) => x.by_agent[s.id] ?? 0))} labels={cost.daily.map((x) => shortDate(x.date))} series={series} format={money} mark={limit || undefined} />
      {series.length > 1 && <Legend items={series} />}
    </Card>
  );
}

const RANGES = [{ id: "1", label: "Today" }, { id: "7", label: "7 days" }, { id: "30", label: "30 days" }];

function Where() {
  const [days, setDays] = useState("1");
  const state = useLoad(() => loadCost(+days), [days], 120_000);
  const c = state.data?.days === +days ? state.data : null;
  const top = c?.projects[0]?.cost || 1;
  return (
    <div className="bg-where">
      <div className="bg-head"><b>Where it went</b><Seg value={days} onChange={setDays} options={RANGES} /></div>
      <div className="two">
        <Card>
          <CardHead title="Projects" right={c ? money(c.total) : ""} />
          <div className="bg-list">
            {!c && <p className="dim">Reading your logs…</p>}
            {c && c.projects.length === 0 && <p className="dim">Nothing spent in this period.</p>}
            {c?.projects.slice(0, 6).map((p) => <HBar key={p.name} label={<ProjectLink name={p.name} />} value={money(p.cost)} fraction={p.cost / top} />)}
          </div>
        </Card>
        <Card>
          <CardHead title="Costliest sessions" right="whole session" />
          {c && c.top_sessions.length === 0 && <p className="empty">No sessions in this period.</p>}
          {c?.top_sessions.map((s) => (
            <div className="row bg-session" key={s.file}>
              <span className="grow"><b><SessionLink file={s.file}>{s.title || "Untitled session"}</SessionLink></b><small className="faint"><AgentLink name={s.agent_name} id={s.agent} size={12} /> in {s.project}, {ago(s.last)}</small></span>
              <span className="bg-num">{money(s.cost)}</span>
            </div>
          ))}
        </Card>
      </div>
    </div>
  );
}

function Agents({ d, limits, save }: { d: BudgetsPage; limits: Record<string, number | undefined>; save: (scope: string, amount: number, id?: string) => void }) {
  const [all, setAll] = useState(false);
  const rows = d.agents.map((a) => ({ ...a, limit: limits[a.id] ?? a.limit ?? 0, spent: d.spend.by_agent[a.id] ?? 0 })).sort((a, b) => b.spent - a.spent || b.limit - a.limit);
  const quiet = rows.filter((a) => a.spent === 0 && a.limit === 0).length;
  const total = rows.reduce((s, a) => s + a.spent, 0) || 1;
  return (
    <Card>
      <CardHead title="By agent, today" right="A daily limit for each agent" />
      {rows.length === 0 && <p className="empty">No agents found yet. Detected agents appear here.</p>}
      {rows.filter((a) => all || a.spent > 0 || a.limit > 0).map((a) => (
        <div className="row ag-brow" key={a.id}>
          <b className="ag-bname"><AgentLink name={a.name} id={a.id} size={18} /></b>
          <span className="grow"><Bar value={a.limit ? Math.min(a.spent / a.limit, 1) : a.spent / total} tone={a.limit ? tone(a.spent / a.limit) : undefined} /></span>
          <span className="dim ag-bval">{a.limit ? `${money(a.spent)} of ${money(a.limit)}` : `${money(a.spent)}, ${Math.round((a.spent / total) * 100)}% of today`}</span>
          <Edit label={`${a.name} daily limit`} value={a.limit} max={d.caps.agent} onSave={(v) => save("agent", v, a.id)} />
        </div>
      ))}
      {quiet > 0 && <div className="row"><Btn onClick={() => setAll(!all)}>{all ? "Hide agents with no spend" : `Show ${quiet} more with no spend today`}</Btn></div>}
    </Card>
  );
}

interface Plan_ { dry_run?: boolean; settings?: string; keeps?: string | null }

function PlanLimits() {
  const [sample, setSample] = useState<LimitStatus>({ plans: samplePlans().slice(1), claude_connected: false });
  const state = useLoad(() => call<LimitStatus>("limits", "status", undefined, () => sample), [sample], 15_000);
  const [ask, setAsk] = useState<(Plan_ & { method: "connect" | "disconnect" }) | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const d = state.data;
  if (!d) return null;
  // The first call changes nothing; it says what would change, and that is what gets confirmed.
  const run = async (method: "connect" | "disconnect", confirm: boolean) => {
    try {
      const r = await call<Plan_>("limits", method, { confirm }, () => confirm ? {} : { dry_run: true, settings: "~/.claude/settings.json", keeps: "~/.claude/statusline.sh" });
      setErr(null);
      if (r.data.dry_run) return setAsk({ ...r.data, method });
      setAsk(null);
      if (r.sample) setSample({ plans: method === "connect" ? samplePlans() : samplePlans().slice(1), claude_connected: method === "connect" });
      else state.reload();
    } catch (e) { setAsk(null); setErr(String(e)); }
  };
  const waiting = d.claude_connected && !d.plans.some((p) => p.agent === "Claude");
  return (
    <section className="card lim-card" aria-label="Plan limits">
      <div className="lim-head"><b className="with-ico"><Ico name="spend" size={15} />Plan limits</b>
        <Btn primary={!d.claude_connected} onClick={() => run(d.claude_connected ? "disconnect" : "connect", false)}>{d.claude_connected ? "Disconnect Claude" : "Connect Claude limits"}</Btn></div>
      {err && <div className="sample" role="alert">{err}</div>}
      {d.plans.length > 0 && <PlanMeters plans={d.plans} />}
      {waiting && <p className="dim">Connected. Claude's numbers appear after its next reply in a terminal session.</p>}
      {!d.claude_connected && <p className="dim">Claude Code only shares its limits with a status line. Connecting adds one that saves a copy on this Mac.</p>}
      <p className="faint">Afterward notifies you at 80% and 95%. A project with its own status line does not report here.</p>
      <Confirm safe open={ask?.method === "connect"} title="Add a status line to Claude Code?" confirm="Connect" onCancel={() => setAsk(null)} onConfirm={() => run("connect", true)}
        body={<>This changes <span className="mono">{ask?.settings}</span>. {ask?.keeps ? <>Your status line (<span className="mono">{ask.keeps}</span>) keeps running.</> : "You have no status line now, and none will show."} A backup of the settings is saved, and Disconnect puts them back.</>} />
      <Confirm safe open={ask?.method === "disconnect"} title="Disconnect Claude limits?" confirm="Disconnect" onCancel={() => setAsk(null)} onConfirm={() => run("disconnect", true)}
        body={<>Your status line in <span className="mono">{ask?.settings}</span> goes back to what it was before.</>} />
    </section>
  );
}
