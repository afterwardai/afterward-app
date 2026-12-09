// The notification panel. What is waiting for you now comes first and is live: it leaves by itself once answered.
// Below it, what happened, one line of history per thing.
import { type MouseEvent } from "react";
import { act, type Activity, type Note, type Task } from "./activity";
import { ToolLogo } from "./brand";
import { ago } from "./format";
import { Ico, type IconName } from "./icons";
import { Btn, Drawer } from "./kit";
import { agentId, Go } from "./links";

interface Row { key: string; at: number; title: string; body: string; route: string; icon: IconName; tone: "" | "ok" | "bad"; agent: string | null; unread: boolean; dismiss: () => void }

const fromNote = (n: Note, fresh: Set<number>): Row => {
  const agent = n.kind === "agent" ? n.title.split(" needs you")[0] : null;
  const failed = n.title.endsWith(" failed");
  return {
    key: `n${n.id}`, at: n.at_ms, title: n.title, body: n.body, route: n.route, agent, unread: fresh.has(n.id),
    icon: n.kind === "disk" ? "disk" : n.kind === "spend" ? "spend" : failed ? "warn" : n.kind === "agent" ? "bell" : "check",
    tone: failed || n.kind === "disk" || n.kind === "spend" ? "bad" : n.kind === "agent" ? "" : "ok",
    dismiss: () => void act("dismiss_note", n.id),
  };
};

const fromTask = (t: Task): Row => ({
  key: `t${t.id}`, at: t.ended_ms ?? t.started_ms, title: t.title, body: t.note, route: t.route, agent: null, unread: false,
  icon: t.status === "done" ? "check" : t.status === "failed" ? "warn" : "stop",
  tone: t.status === "done" ? "ok" : t.status === "failed" ? "bad" : "",
  dismiss: () => void act("dismiss", t.id),
});

function Mark({ row }: { row: Row }) {
  const id = row.agent ? agentId(row.agent) : null;
  return <span className={"ntf-mark " + row.tone}>{id ? <ToolLogo id={id} name={row.agent!} size={18} /> : <Ico name={row.icon} size={16} />}</span>;
}

/** `fresh` holds the notes that were unread when the panel opened. */
export function Notifications({ open, onClose, activity, fresh }: { open: boolean; onClose: () => void; activity: Activity; fresh: Set<number> }) {
  const waiting = activity.agents?.waiting ?? [];
  const asking = new Set(waiting.map((w) => w.route));
  const notes = activity.notes.filter((n) => !(n.kind === "agent" && asking.has(n.route)));
  // A long task is both a note and a finished task: say it once.
  const told = new Set(notes.filter((n) => n.kind === "task" || n.kind === "rule").map((n) => `${n.route} ${n.body}`));
  const earlier = [
    ...notes.map((n) => fromNote(n, fresh)),
    ...activity.tasks.filter((t) => t.status !== "running" && !told.has(`${t.route} ${t.note}`)).map(fromTask),
  ].sort((a, b) => b.at - a.at);
  // Capture, because links stop the click from bubbling; later, so the link is still there to be followed.
  const follow = (e: MouseEvent) => { if ((e.target as Element).closest("a")) window.setTimeout(onClose); };

  return (
    <Drawer open={open} onClose={onClose} title="Notifications" narrow>
      <div className="ntf" onClickCapture={follow}>
        {waiting.length === 0 && earlier.length === 0 && <p className="dim">Nothing yet. Agents waiting for you, finished scans and low disk space show up here.</p>}
        {waiting.length > 0 && (
          <section>
            <h3>Waiting for you <span>{waiting.length}</span></h3>
            <ul className="ntf-now">
              {waiting.map((w) => {
                const id = agentId(w.kind);
                return (
                  <li key={w.pid}>
                    <Go to={"#/" + w.route} className="ntf-row" title={w.title}>
                      <span className="ntf-mark">{id ? <ToolLogo id={id} name={w.kind} size={18} /> : <Ico name="bell" size={16} />}</span>
                      <span className="ntf-text"><b>{w.project || w.kind}</b><span>{w.title}</span><small>{w.kind}</small></span>
                    </Go>
                  </li>
                );
              })}
            </ul>
          </section>
        )}
        {earlier.length > 0 && (
          <section>
            <div className="ntf-head"><h3>Earlier</h3><Btn onClick={() => void act("clear")}>Clear all</Btn></div>
            <ul>
              {earlier.map((r) => (
                <li key={r.key} className={r.unread ? "unread" : ""}>
                  <Go to={"#/" + r.route} className="ntf-row" title={r.body}>
                    <Mark row={r} />
                    <span className="ntf-text"><b>{r.title}</b><span>{r.body}</span><small>{r.unread && <em>New</em>}{ago(new Date(r.at).toISOString())}</small></span>
                  </Go>
                  <button className="dock-x" aria-label={`Dismiss: ${r.title}`} title="Dismiss" onClick={r.dismiss}>×</button>
                </li>
              ))}
            </ul>
          </section>
        )}
      </div>
    </Drawer>
  );
}
