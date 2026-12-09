// What is going on right now, on every screen: agents, background tasks and notifications, each a click away.
// Mirrors afterward-core::activity. One poller serves everyone who asks.
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { call } from "./api";
import { Ico } from "./icons";
import { Go, navigate } from "./links";
import { Btn, Drawer } from "./kit";
import { Removal, useKeptRun } from "./removal";
import { Notifications } from "./notifications";

export interface Task {
  id: number; key: string; title: string; route: string; status: "running" | "done" | "failed" | "cancelled";
  note: string; done: number; total: number; steps: { id: string; ok: boolean }[]; started_ms: number; ended_ms: number | null; cancellable: boolean;
}
export interface Note { id: number; kind: "task" | "agent" | "disk" | "rule" | "spend"; title: string; body: string; route: string; at_ms: number; read: boolean }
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
const LEAVE_MS = 220;

const count = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;
const taskLine = (t: Task, seconds: number) =>
  t.status !== "running" ? t.note : t.total ? `${t.done + 1} of ${t.total}${t.note ? `: ${t.note}` : ""}` : t.note || `${seconds} s`;

/** One line for everything going on: what needs you first, then what is moving, then how it ended. */
function summary(a: Activity, seconds: number) {
  const running = a.tasks.filter((t) => t.status === "running");
  const failed = a.tasks.filter((t) => t.status === "failed");
  const finished = a.tasks.filter((t) => t.status !== "running");
  const needs = a.agents?.needs_input ?? 0;
  const agents = a.agents?.running ? `${count(a.agents.running, "agent")} running` : "";
  if (needs) return { mark: "wait", title: `${count(needs, "agent")} need${needs === 1 ? "s" : ""} you`, line: running.length ? `${count(running.length, "task")} running` : agents };
  if (running.length === 1) return { mark: "spin", title: running[0].title, line: taskLine(running[0], seconds) };
  if (running.length) return { mark: "spin", title: `${count(running.length, "task")} running`, line: running.map((t) => t.title).join(", ") };
  if (failed.length) return { mark: "failed", title: `${count(failed.length, "task")} failed`, line: failed[0].title };
  if (agents) return { mark: a.agents!.working ? "work" : "idle", title: agents, line: finished.length ? `${count(finished.length, "task")} finished` : `${a.agents!.working} working` };
  if (finished.length) return { mark: "done", title: finished[0].title, line: finished[0].note };
  return { mark: "idle", title: "Nothing running", line: "" };
}

export function ActivityDock() {
  const a = useActivity();
  const [inbox, setInbox] = useState(false);
  const [fresh, setFresh] = useState(new Set<number>());
  const [open, setOpen] = useState(false);
  const leaving = useRef<number | undefined>(undefined);
  const [picked, setPicked] = useState<number | null>(null);
  const running = a?.tasks.filter((t) => t.status === "running") ?? [];
  const seconds = useElapsed(running.length === 1 ? running[0].started_ms : null);
  useEffect(() => () => window.clearTimeout(leaving.current), []);
  if (!a) return null;
  const { agents } = a;
  const shown = a.tasks.find((t) => t.id === picked) ?? null;
  const look = (id: number) => { setOpen(false); setPicked(id); };
  const finished = a.tasks.filter((t) => t.status !== "running");
  const more = !!agents?.running || a.tasks.length > 0;
  const now = summary(a, seconds);
  const show = () => { window.clearTimeout(leaving.current); setOpen(true); };
  const hide = () => { window.clearTimeout(leaving.current); leaving.current = window.setTimeout(() => setOpen(false), LEAVE_MS); };
  return (
    <section className="dock" aria-label="Activity">
      <div className="dock-bar">
        <div className="dock-now" onMouseEnter={show} onMouseLeave={hide}
          onBlur={(e) => { if (!e.currentTarget.contains(e.relatedTarget)) hide(); }}
          onKeyDown={(e) => { if (e.key === "Escape") setOpen(false); }}>
          <button className={"dock-row " + now.mark} onClick={show} aria-expanded={open && more} aria-haspopup="true">
            {now.mark === "spin" ? <i className="dock-spin" /> : now.mark === "done" ? <Ico name="check" size={14} /> : now.mark === "failed" ? <Ico name="warn" size={14} /> : <i className={"dock-dot " + now.mark} />}
            <span className="dock-text"><b>{now.title}</b>{now.line && <small>{now.line}</small>}</span>
            {more && <span className="dock-more" aria-hidden="true">›</span>}
          </button>
          {open && more && (
            <div className="dock-fly" onClick={(e) => { if ((e.target as Element).closest("a")) setOpen(false); }}>
              {agents && agents.running > 0 && (
                <Go to={to("sessions/live")} className="dock-row">
                  <i className={"dock-dot" + (agents.needs_input ? " wait" : agents.working ? " work" : "")} />
                  <span className="dock-text"><b>{count(agents.running, "agent")} running</b>
                    <small>{agents.needs_input ? `${agents.needs_input} need${agents.needs_input === 1 ? "s" : ""} you` : `${agents.working} working`}</small></span>
                </Go>
              )}
              {agents?.waiting.map((w) => (
                <Go key={w.pid} to={to(w.route)} className="dock-row sub" title={`${w.kind} is waiting for you`}>
                  <span className="dock-text"><small>{w.title || w.project}</small></span>
                </Go>
              ))}
              {running.length > 0 && <div className="dock-group">{running.map((t) => <TaskRow key={t.id} t={t} onLook={look} />)}</div>}
              {finished.length > 0 && <div className="dock-group">{finished.map((t) => <TaskRow key={t.id} t={t} onLook={look} />)}</div>}
            </div>
          )}
        </div>
        <button className="dock-inbox" aria-label={a.unread ? `Notifications, ${a.unread} unread` : "Notifications"} title="Notifications"
          onClick={() => { setFresh(new Set(a.notes.filter((n) => !n.read).map((n) => n.id))); setInbox(true); void act("read"); }}>
          <Ico name="bell" size={16} />
          {a.unread > 0 && <em>{a.unread > 99 ? "99+" : a.unread}</em>}
        </button>
      </div>
      <Drawer open={!!shown} onClose={() => setPicked(null)} title={shown?.title ?? ""}>
        {shown && <TaskDetail key={shown.id} t={shown} onClose={() => setPicked(null)} />}
      </Drawer>
      <Notifications open={inbox} onClose={() => setInbox(false)} activity={a} fresh={fresh} />
    </section>
  );
}

/** Work that changes this Mac is watched in a drawer. A read takes you to the page that shows what it found. */
const changes = (t: Task) => /remove|move|clean|archive|maintenance|rule_run|install/.test(t.key);

function TaskRow({ t, onLook }: { t: Task; onLook: (id: number) => void }) {
  const running = t.status === "running";
  const seconds = useElapsed(running ? t.started_ms : null);
  const line = taskLine(t, seconds);
  const title = `${t.title}${t.note ? `\n${t.note}` : ""}`;
  const inside = <>
    {running ? <i className="dock-spin" /> : <Ico name={t.status === "done" ? "check" : t.status === "failed" ? "warn" : "stop"} size={14} />}
    <span className="dock-text"><b>{t.title}</b><small>{line}</small>
      {running && t.total > 0 && <progress value={t.done} max={t.total} aria-label={`${t.title} progress`} />}</span>
  </>;
  return (
    <div className={"dock-task " + t.status}>
      {changes(t) ? <button type="button" className="dock-row" title={title} aria-haspopup="dialog" onClick={() => onLook(t.id)}>{inside}</button>
        : <Go to={to(t.route)} className="dock-row" title={title}>{inside}</Go>}
      {running ? t.cancellable && <button className="dock-x" aria-label={`Stop: ${t.title}`} title="Stop" onClick={() => void act("cancel", t.id)}><Ico name="stop" size={12} /></button>
        : <button className="dock-x" aria-label={`Dismiss: ${t.title}`} title="Dismiss" onClick={() => void act("dismiss", t.id)}>×</button>}
    </div>
  );
}

/** Docker names unnamed things with 64 hex digits. */
const short = (id: string) => id.replace(/(?:sha256:)?\b([0-9a-f]{12})[0-9a-f]{20,}\b/g, "$1…");

function TaskDetail({ t, onClose }: { t: Task; onClose: () => void }) {
  const kept = useKeptRun(t.key, t.started_ms);
  const running = t.status === "running";
  const seconds = useElapsed(running ? t.started_ms : null);
  const foot = (
    <div className="acts end">
      {running && t.cancellable && <Btn onClick={() => void act("cancel", t.id)}>Stop</Btn>}
      {!running && <Btn onClick={() => { void act("dismiss", t.id); onClose(); }}>Dismiss</Btn>}
      <Btn primary onClick={() => { navigate(to(t.route)); onClose(); }}>Open the page</Btn>
    </div>
  );
  // The full list with names and sizes, when this window started the work.
  if (kept) return <>
    {!kept.run.result && <p className="faint">You can close this. It carries on and stays in the sidebar.</p>}
    <Removal run={kept.run} trash={kept.trash} />
    {foot}
  </>;
  return <>
    <p><b>{running ? taskLine(t, seconds) : t.note || "Done"}</b></p>
    {running && t.total > 0 && <progress className="task-bar" value={t.done} max={t.total} aria-label={`${t.title} progress`} />}
    {t.steps.length > 0 && (
      <ul className="task-steps">
        {t.steps.map((s) => <li key={s.id} className={s.ok ? "" : "failed"}><Ico name={s.ok ? "check" : "warn"} size={14} /><span className="mono">{short(s.id)}</span>{!s.ok && <small>Did not go</small>}</li>)}
      </ul>
    )}
    {foot}
  </>;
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
