// How close each agent's plan is to its limit. Mirrors glean-core::limits. Used by Today, Budgets and the menu bar.
import { Bar } from "./kit";

export interface LimitWindow { id: "five_hour" | "weekly"; label: string; used_pct: number; resets_at: number; runs_out_in: number | null }
export interface Plan { agent: string; windows: LimitWindow[]; as_of: number | null }
export interface LimitStatus { plans: Plan[]; claude_connected: boolean }

const at = (s: number) => Math.floor(Date.now() / 1000) + s;
// Sample for the browser preview, where there is no core to ask.
export const samplePlans = (): Plan[] => [
  { agent: "Claude", as_of: at(-90), windows: [
    { id: "five_hour", label: "5 hours", used_pct: 82, resets_at: at(2 * 3600 + 600), runs_out_in: 2400 },
    { id: "weekly", label: "Week", used_pct: 34, resets_at: at(3 * 86_400), runs_out_in: null }] },
  { agent: "Codex", as_of: null, windows: [
    { id: "five_hour", label: "5 hours", used_pct: 12, resets_at: at(4 * 3600), runs_out_in: null },
    { id: "weekly", label: "Week", used_pct: 3, resets_at: at(5 * 86_400), runs_out_in: null }] },
];

const length = (s: number) => {
  const m = Math.max(1, Math.round(s / 60));
  return m < 60 ? `${m} min` : m < 48 * 60 ? `${Math.floor(m / 60)} h ${m % 60} min` : `${Math.round(m / 1440)} days`;
};

function when(w: LimitWindow) {
  const left = w.resets_at - Date.now() / 1000;
  return w.runs_out_in === null ? `Resets in ${length(left)}` : `Runs out in ${length(w.runs_out_in)}, resets in ${length(left)}`;
}

export function PlanMeters({ plans }: { plans: Plan[] }) {
  return (
    <div className="lim">
      {plans.map((p) => (
        <div className="lim-plan" key={p.agent}>
          <b>{p.agent}{p.as_of !== null && Date.now() / 1000 - p.as_of > 3600 && <small className="faint">as of {length(Date.now() / 1000 - p.as_of)} ago</small>}</b>
          {p.windows.map((w) => (
            <div className="lim-row" key={w.id}>
              <span className="lim-name">{w.label}</span>
              <Bar value={w.used_pct / 100} tone={w.used_pct >= 95 ? "red" : w.used_pct >= 80 ? "amber" : undefined} />
              <span className="lim-pct">{Math.round(w.used_pct)}%</span>
              <small className={w.runs_out_in === null ? "faint" : "lim-warn"} title={new Date(w.resets_at * 1000).toLocaleString()}>{when(w)}</small>
            </div>
          ))}
        </div>
      ))}
    </div>
  );
}
