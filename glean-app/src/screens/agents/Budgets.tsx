import { Ico } from "../../icons";
import { useEffect, useState } from "react";
import { Bar, Btn, Card, CardHead, Page, useLoad } from "../../kit";
import { call } from "../../api";
import { loadBudgets, money, sampleBudgets, type BudgetsPage } from "./data";
import { AgentLink } from "../../links";

export function Budgets() {
  const state = useLoad(() => loadBudgets(), []);
  return <Page title="Budgets" subtitle="Spend limits for you, then for each agent" state={state}>{(d) => <Body d={d} reload={state.reload} />}</Page>;
}

function Body({ d, reload }: { d: BudgetsPage; reload: () => void }) {
  const [err, setErr] = useState<string | null>(null);
  const save = async (scope: string, amount: number, id?: string) => {
    try { await call("agents", "set_budget", { scope, amount, id }, () => sampleBudgets()); setErr(null); reload(); } catch (e) { setErr(String(e)); }
  };
  return (
    <>
      {!d.spend.available && <div className="sample" role="note">Spend is not connected yet, so bars stay empty. Limits are saved now and start counting once Cost can be read from your session logs.</div>}
      {err && <div className="sample" role="alert">{err}</div>}
      <div className="two">
        <Limit title="Daily budget" spent={d.spend.today} value={d.limits.daily} step={5} max={d.caps.daily} onSave={(v) => save("daily", v)} />
        <Limit title="Weekly budget" spent={d.spend.week} value={d.limits.weekly} step={25} max={d.caps.weekly} onSave={(v) => save("weekly", v)} />
      </div>
      <Card>
        <CardHead title="By agent, today" right="A daily limit for each agent" />
        {d.agents.length === 0 && <p className="empty">No agents found yet. Detected agents appear here.</p>}
        {d.agents.map((a) => {
          const spent = d.spend.by_agent[a.id] ?? (d.spend.available ? 0 : null);
          return (
            <div className="row ag-brow" key={a.id}>
              <b className="ag-bname"><AgentLink name={a.name} id={a.id} size={18} /></b>
              <span className="grow">{a.limit && spent != null ? <Bar value={spent / a.limit} tone={spent / a.limit >= 1 ? "red" : spent / a.limit > .8 ? "amber" : undefined} /> : <Bar value={0} />}</span>
              <span className="dim ag-bval">{spent == null ? (a.limit ? `limit ${money(a.limit)}` : "no limit") : a.limit ? `${money(spent)} of ${money(a.limit)}` : `${money(spent)} · no limit`}</span>
              <Num label={`${a.name} daily limit`} value={a.limit ?? 0} step={5} max={d.caps.agent} onSave={(v) => save("agent", v, a.id)} />
            </div>);
        })}
      </Card>
      <p className="dim">{d.note} Afterward shows a bar turning amber at 80% and red at the limit, here, on Today and in Cost. Estimated at public API list prices, from your session logs. 0 turns a limit off.</p>
    </>
  );
}

function Limit({ title, spent, value, step, max, onSave }: { title: string; spent: number | null; value: number; step: number; max: number; onSave: (v: number) => void }) {
  const on = value > 0, f = on && spent != null ? Math.min(spent / value, 1) : 0;
  return (
    <Card pad>
      <span className="dim with-ico"><Ico name="spend" size={14} />{title}</span>
      <div className="ag-big"><span className="fig">{spent == null ? "—" : money(spent)}</span><span className="dim">{on ? `of ${money(value)}` : "no limit set"}</span></div>
      <Bar value={f} tone={f >= 1 ? "red" : f > .8 ? "amber" : undefined} />
      <div className="ag-limit"><span>Limit {on ? <b>{money(value)}</b> : <b>off</b>}</span><Num label={`${title} limit`} value={value} step={step} max={max} onSave={onSave} /></div>
    </Card>
  );
}

/** A number box with minus and plus. Saves on blur, Enter or a button, never while typing. */
function Num({ label, value, step, max, onSave }: { label: string; value: number; step: number; max: number; onSave: (v: number) => void }) {
  const [v, setV] = useState(String(value));
  useEffect(() => setV(String(value)), [value]);
  const commit = (n: number) => { const c = Math.min(max, Math.max(0, Math.round(n * 100) / 100)); setV(String(c)); if (c !== value) onSave(c); };
  const cur = Number(v) || 0;
  return (
    <span className="ag-num">
      <Btn onClick={() => commit(cur - step)} title="Lower">−</Btn>
      <input inputMode="decimal" aria-label={label} value={v} onChange={(e) => setV(e.target.value.replace(/[^0-9.]/g, ""))} onBlur={() => commit(Number(v) || 0)} onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()} />
      <Btn onClick={() => commit(cur + step)} title="Raise">+</Btn>
    </span>
  );
}
