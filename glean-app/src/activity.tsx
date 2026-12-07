// What is going on right now, on every screen: agents, background tasks and notifications, each a click away.
// Mirrors glean-core::activity. One poller serves everyone who asks.
import { useEffect, useState, useSyncExternalStore } from "react";
import { call } from "./api";
import { Ico } from "./icons";
import { Go } from "./links";
import { Notifications } from "./notifications";

export interface Task {
  id: number; key: string; title: string; route: string; status: "running" | "done" | "failed" | "cancelled";
  note: string; done: number; total: number; steps: { id: string; ok: boolean }[]; started_ms: number; ended_ms: number | null; cancellable: boolean;
}
export interface Note { id: number; kind: "task" | "agent" | "disk" | "rule"; title: string; body: string; route: string; at_ms: number; read: boolean }
export interface Waiting { pid: number; kind: string; project: string; title: string; route: string }
export interface Activity { tasks: Task[]; notes: Note[]; unread: number; agents: { running: number; working: number; needs_input: number; waiting: Waiting[] } | null }

const task = (id: number, key: string, title: string, route: string, status: Task["status"], note: string, extra: Partial<Task> = {}): Task =>
  ({ id, key, title, route, status, note, done: 0, total: 0, steps: [], started_ms: Date.now() - 40_000, ended_ms: status === "running" ? null : Date.now() - 120_000, cancellable: false, ...extra });
// Sample for the browser preview, where there is no core to ask.
let sample: Activity = {
  tasks: [
    task(3, "agents.skill_scan", "Scanning skills", "agents/skills", "running", "code-review", { done: 4, total: 12, cancellable: true }),
    task(2, "disk.map", "Mapping storage", "cleanup/overview", "running", ""),
    task(1, "disk.scan", "Scanning for things to clear", "cleanup/clean", "done", "103 GB safe to clear"),
  ],
  notes: [{ id: 1, kind: "agent", title: "Claude Code needs you in api-server", body: "Add retry with backoff to the billing webhook handler", route: "sessions/history?session=earlier", at_ms: Date.now() - 180_000, read: false },
    { id: 2, kind: "disk", title: "Low disk space", body: "Only 18 GB free.", route: "cleanup/clean", at_ms: Date.now() - 900_000, read: true }],
  unread: 1,
  agents: { running: 4, working: 2, needs_input: 1, waiting: [{ pid: 1, kind: "Claude Code", project: "api-server", title: "Add retry with backoff to the billing webhook handler", route: "sessions/live" }] },
};

// MARK: the store

let state: Activity | null = null;
let timer: number | undefined;
const watchers = new Set<() => void>();

async function poll() {
  window.clearTimeout(timer);
  try {
    const next = (await call<Activity>("activity", "get", undefined, () => sample)).data;
    // Quiet unless something changed, so an idle app does not redraw every few seconds.
    if (JSON.stringify(next) !== JSON.stringify(state)) { state = next; watchers.forEach((f) => f()); }
  } catch { /* the next round tries again */ }
  window.clearTimeout(timer);
  if (watchers.size) timer = window.setTimeout(poll, state?.tasks.some((t) => t.status === "running") ? 900 : 2500);
}

function subscribe(f: () => void) {
  watchers.add(f);
  if (watchers.size === 1) void poll();
  return () => { watchers.delete(f); if (!watchers.size) window.clearTimeout(timer); };
}

export const useActivity = () => useSyncExternalStore(subscribe, () => state);
export const useTask = (key: string) => useActivity()?.tasks.find((t) => t.key === key) ?? null;
/** Ask again now: right after starting something, so it shows without waiting for the next round. */
export const refreshActivity = (afterMs = 0) => { window.setTimeout(poll, afterMs); };

export async function act(method: "cancel" | "dismiss" | "dismiss_note" | "clear" | "read", id?: number) {
  await call("activity", method, id === undefined ? {} : { id }, () => {
    if (method === "cancel") sample = { ...sample, tasks: sample.tasks.map((t) => (t.id === id ? { ...t, status: "cancelled", note: "Stopped", ended_ms: Date.now() } : t)) };
    if (method === "dismiss") sample = { ...sample, tasks: sample.tasks.filter((t) => t.id !== id) };
    if (method === "dismiss_note") sample = { ...sample, notes: sample.notes.filter((n) => n.id !== id) };
    if (method === "clear") sample = { ...sample, tasks: sample.tasks.filter((t) => t.status === "running"), notes: [], unread: 0 };
    if (method === "read") sample = { ...sample, unread: 0, notes: sample.notes.map((n) => ({ ...n, read: true })) };
    return {};
  });
  await poll();
}

// MARK: the sidebar

const to = (route: string) => "#/" + route;
const FINISHED_SHOWN = 3;

export function ActivityDock() {
  const a = useActivity();
  const [inbox, setInbox] = useState(false);
  const [fresh, setFresh] = useState(new Set<number>());
  if (!a) return null;
  const running = a.tasks.filter((t) => t.status === "running");
  const finished = a.tasks.filter((t) => t.status !== "running");
  const { agents } = a;
  return (
    <section className="dock" aria-label="Activity">
      {agents && agents.running > 0 && (
        <Go to={to("sessions/live")} className="dock-row">
          <i className={"dock-dot" + (agents.needs_input ? " wait" : agents.working ? " work" : "")} />
          <span className="dock-text"><b>{agents.running} agent{agents.running === 1 ? "" : "s"} running</b>
            <small>{agents.needs_input ? `${agents.needs_input} need${agents.needs_input === 1 ? "s" : ""} you` : `${agents.working} working`}</small></span>
        </Go>
      )}
      {agents?.waiting.slice(0, 2).map((w) => (
        <Go key={w.pid} to={to(w.route)} className="dock-row sub" title={`${w.kind} is waiting for you`}>
          <span className="dock-text"><small>{w.title || w.project}</small></span>
        </Go>
      ))}
      {running.map((t) => <TaskRow key={t.id} t={t} />)}
      {finished.slice(0, FINISHED_SHOWN).map((t) => <TaskRow key={t.id} t={t} />)}
      <button className="dock-row dock-inbox" onClick={() => { setFresh(new Set(a.notes.filter((n) => !n.read).map((n) => n.id))); setInbox(true); void act("read"); }}>
        <Ico name="bell" size={15} /><span className="dock-text"><b>Notifications</b></span>
        {a.unread > 0 && <em aria-label={`${a.unread} unread`}>{a.unread}</em>}
      </button>
      <Notifications open={inbox} onClose={() => setInbox(false)} activity={a} fresh={fresh} />
    </section>
  );
}

function TaskRow({ t }: { t: Task }) {
  const running = t.status === "running";
  const seconds = useElapsed(running ? t.started_ms : null);
  const line = running ? (t.total ? `${t.done + 1} of ${t.total}${t.note ? `: ${t.note}` : ""}` : t.note || `${seconds} s`) : t.note;
  return (
    <div className={"dock-task " + t.status}>
      <Go to={to(t.route)} className="dock-row" title={`${t.title}${t.note ? `\n${t.note}` : ""}`}>
        {running ? <i className="dock-spin" /> : <Ico name={t.status === "done" ? "check" : t.status === "failed" ? "warn" : "stop"} size={14} />}
        <span className="dock-text"><b>{t.title}</b><small>{line}</small>
          {running && t.total > 0 && <progress value={t.done} max={t.total} aria-label={`${t.title} progress`} />}</span>
      </Go>
      {running ? t.cancellable && <button className="dock-x" aria-label={`Stop: ${t.title}`} title="Stop" onClick={() => void act("cancel", t.id)}><Ico name="stop" size={12} /></button>
        : <button className="dock-x" aria-label={`Dismiss: ${t.title}`} title="Dismiss" onClick={() => void act("dismiss", t.id)}>×</button>}
    </div>
  );
}

function useElapsed(since: number | null) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (since === null) return;
    const t = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(t);
  }, [since]);
  return since === null ? 0 : Math.max(0, Math.round((now - since) / 1000));
}
