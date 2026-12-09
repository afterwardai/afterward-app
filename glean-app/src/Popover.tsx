// The window under the menu bar item: who needs you, what you can get back, what today cost. It only reads; every
// button that changes anything opens the app, where the review is.
import { useEffect, useRef } from "react";
import { call } from "./api";
import { Mark } from "./brand";
import { ago, bytes } from "./format";
import { Ico } from "./icons";
import { Btn, useLoad } from "./kit";
import { PlanMeters, samplePlans, type Plan } from "./limits";
import { applyAppearance, type Look } from "./screens/settings/appearance";
import "./screens/settings/style.css";

interface Waiting { pid: number; kind: string; project: string; title: string; route: string }
interface Status {
  last: { at: number; safe_bytes: number; projects: number; workspaces: number } | null; scanning: boolean;
  spend: { today: number; yesterday: number; days: { date: string; cost: number }[] }; budget_daily: number;
  disk_total: number; disk_free: number; agents: { running: number; working: number; needs_input: number; waiting: Waiting[] } | null; plans: Plan[];
}

const sample = (): Status => ({
  last: { at: Date.now() / 1000 - 7200, safe_bytes: 103e9, projects: 13, workspaces: 7 }, scanning: false,
  spend: { today: 12.4, yesterday: 18.1, days: [8.2, 21.4, 15.9, 26.3, 9.1, 18.1, 12.4].map((cost, i) => ({ date: new Date(Date.now() - (6 - i) * 864e5).toISOString().slice(0, 10), cost })) },
  plans: samplePlans(), budget_daily: 30, disk_total: 994e9, disk_free: 612e9,
  agents: { running: 4, working: 2, needs_input: 1, waiting: [{ pid: 1, kind: "Claude Code", project: "web-app", title: "Add a CSV export to the orders table", route: "sessions/live" }] },
});

const native = () => "__TAURI_INTERNALS__" in window;
const shell = async (cmd: string, args: Record<string, unknown>) => { if (native()) await (await import("@tauri-apps/api/core")).invoke(cmd, args); };
const open = (route?: string) => shell("open_main", { route: route ?? null });

const money = (n: number) => n.toLocaleString("en-US", { style: "currency", currency: "USD", minimumFractionDigits: Number.isInteger(n) || n >= 100 ? 0 : 2, maximumFractionDigits: Number.isInteger(n) || n >= 100 ? 0 : 2 });
const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;
// Noon, so the weekday does not slip across a time zone.
const weekday = (date: string) => new Date(`${date}T12:00:00`).toLocaleDateString("en-US", { weekday: "narrow" });

export function Popover() {
  const state = useLoad(() => call<Status>("background", "status", undefined, sample), [], 4000);
  const box = useRef<HTMLDivElement>(null);
  const s = state.data;
  useEffect(() => { document.documentElement.classList.add("is-popover"); }, []);
  // The look can change in the main window while this one is hidden.
  useEffect(() => { call<{ appearance: Look }>("settings", "get", undefined, () => ({ appearance: "light" })).then((r) => applyAppearance(r.data.appearance)).catch(() => undefined); }, [s]);
  useEffect(() => {
    if (!box.current) return;
    const fit = new ResizeObserver(([e]) => { shell("popover_height", { height: Math.ceil(e.borderBoxSize[0].blockSize) }); });
    fit.observe(box.current);
    return () => fit.disconnect();
  }, []);

  return (
    <div className="pop" ref={box}>
      <header><Mark size={18} /><b>Afterward</b>
        <span role="status">{s?.scanning ? <><i className="dock-spin" />Scanning</> : s?.last ? `Scanned ${ago(new Date(s.last.at * 1000).toISOString())}` : s ? "Not scanned yet" : ""}</span></header>
      {state.error && <section className="card"><p>{state.error}</p></section>}
      {!s && !state.error && <section className="card"><p className="dim">Reading this Mac…</p></section>}
      {s && <>
        {s.agents?.waiting.slice(0, 3).map((w) => (
          <button className="pop-wait" key={w.pid} onClick={() => open(w.route)}>
            <i className="dock-dot wait" aria-hidden="true" /><span><b>{w.kind} needs you in {w.project}</b><small>{w.title}</small></span><span aria-hidden="true">›</span>
          </button>
        ))}
        {s.plans.length > 0 && <button className="card pop-limits" onClick={() => open("agents/budgets")} title="Open Budgets"><small>Plan limits</small><PlanMeters plans={s.plans} /></button>}
        <Space s={s} />
        <Spent s={s} />
      </>}
      <footer>
        <span className="faint">{!s?.agents ? "" : !s.agents.running ? "No agents running" : `${plural(s.agents.running, "agent")}, ${s.agents.working} working`}</span>
        <button className="pop-icon" title="Scan now" aria-label="Scan now" disabled={s?.scanning} onClick={() => call("background", "scan", undefined, () => ({})).then(state.reload)}><Ico name="scan" size={15} /></button>
        <Btn onClick={() => open()}>Open Afterward</Btn>
      </footer>
    </div>
  );
}

/** What can be cleared, drawn on the disk it would free. */
function Space({ s }: { s: Status }) {
  const l = s.last;
  const safe = l?.safe_bytes ?? 0;
  const used = Math.max(0, s.disk_total - s.disk_free);
  const share = (n: number) => `${s.disk_total ? (100 * n) / s.disk_total : 0}%`;
  const parts = l ? [l.projects > 0 && `build folders from ${plural(l.projects, "project")}`, l.workspaces > 0 && plural(l.workspaces, "finished workspace")].filter(Boolean).join(" and ") : "";
  return (
    <section className="card">
      <small>{safe ? "Safe to clear" : "Disk"}</small>
      <div className="pop-fig">{safe ? bytes(safe) : l ? "Nothing to clear" : s.scanning ? "Measuring…" : `${bytes(s.disk_free)} free`}</div>
      <p>{safe ? (parts ? parts[0].toUpperCase() + parts.slice(1) : "Caches and other things that come back")
        : !l && s.scanning ? "The first scan can take a few minutes." : l ? "Your build folders and caches are small." : "Scan to see what you can get back."}</p>
      {s.disk_total > 0 && <>
        {!l && s.scanning ? <div className="sweep" aria-hidden="true" /> : <div className="pop-disk" role="img" aria-label={`${bytes(s.disk_free)} free of ${bytes(s.disk_total)}${safe ? `, ${bytes(safe)} of the used space is safe to clear` : ""}`}>
          <i style={{ width: share(used - Math.min(safe, used)) }} />{safe > 0 && <i className="gain" style={{ width: share(Math.min(safe, used)) }} />}</div>}
        <div className="pop-legend"><span>{bytes(s.disk_free)} free of {bytes(s.disk_total)}</span>{safe > 0 && <span><b>{bytes(Math.min(s.disk_total, s.disk_free + safe))}</b> after</span>}</div>
      </>}
      {safe > 0 && <button className="btn primary pop-go" onClick={() => open("cleanup/clean")}>Review and clear</button>}
    </section>
  );
}

/** Today against the week, so a big number can be read as high or ordinary. */
function Spent({ s }: { s: Status }) {
  const { today, yesterday, days } = s.spend;
  const budget = s.budget_daily;
  const max = Math.max(budget, ...days.map((d) => d.cost), 0.01);
  return (
    <button className="card pop-spend" onClick={() => open("insights/cost")} title="Open Cost">
      <span><small>Spent today</small><span className="pop-fig">{money(today)}</span>
        <p>{budget > 0 ? (today > budget ? `${money(today - budget)} over ${money(budget)} limit` : `of ${money(budget)} limit`) : `Yesterday ${money(yesterday)}`}</p>
        <p className="faint">At list prices</p></span>
      <span className="pop-days" aria-hidden="true">
        {days.map((d, i) => <span key={d.date}><i className={(i === days.length - 1 ? "today" : "") + (budget > 0 && d.cost > budget ? " over" : "")} style={{ height: `${Math.max(3, (44 * d.cost) / max)}px` }} /><small>{weekday(d.date)}</small></span>)}
      </span>
    </button>
  );
}
