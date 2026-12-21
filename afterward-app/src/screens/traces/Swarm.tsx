// The running agents as a place: a 3D office, space station or floor plan (Floor3D), with a roster beside it
// that reads the same agents as a list, so 20 agents stay readable. Picking either opens that agent's details.
import { lazy, Suspense, useEffect, useState } from "react";
import { Ico } from "../../icons";
import type { IconName } from "../../icons";
import { Btn, Seg, Tag } from "../../kit";
import { call } from "../../api";
import { ago, bytes } from "../../format";
import { duration, money } from "./fmt";
import { AgentLink, Go, navigate, projectHref, SessionLink, sessionHref } from "../../links";
import { folder, growing, name, total } from "./who";
import type { AgentState, LiveAgent, StepKind } from "./types";

export type Layout = "office" | "station" | "plan";
const LAYOUTS: { id: Layout; label: string }[] = [{ id: "office", label: "Office" }, { id: "station", label: "Station" }, { id: "plan", label: "Floor plan" }];
const LOUNGE: Record<Layout, string> = { office: "Lounge", station: "Docking bay", plan: "Idle" };
const STATE: Record<AgentState, { label: string; tone?: "amber" | "blue" }> = {
  needs_input: { label: "Waiting for you", tone: "amber" }, working: { label: "Working", tone: "blue" }, idle: { label: "Idle" }, unknown: { label: "Running" },
};
const ORDER: AgentState[] = ["needs_input", "working", "unknown", "idle"];
const KIND_ICON: Record<StepKind, IconName> = {
  shell: "terminal", read: "doc", search: "search", edit: "edit", web: "web", agent: "agents", mcp: "network", plan: "plan", ask: "ask", other: "tools",
  reply: "sessions", think: "models", prompt: "sessions",
};
/** Team colours: muted, and clear of the blue and amber that mean working and waiting. */

/** A choice kept across visits. Storage can be blocked; then it lasts until reload. */
export function useStored<T extends string>(key: string, fallback: T): [T, (v: T) => void] {
  const [v, set] = useState<T>(() => { try { return (localStorage.getItem(key) as T) || fallback; } catch { return fallback; } });
  return [v, (n: T) => { set(n); try { localStorage.setItem(key, n); } catch { /* blocked */ } }];
}

/** One line on what an agent is up to: the question, or the step in progress. */
function line(a: LiveAgent): string {
  const x = a.activity;
  if (a.state === "needs_input") return x?.ask ?? (x?.doing ? `Wants to: ${x.doing}` : "Stopped on a question or a permission");
  if (!x) return a.state === "unknown" ? "Does not say what it is doing" : "No session log found";
  if (a.state === "idle") return x.reply ?? (x.doing || "Finished its last reply");
  return x.doing || "Working";
}
const Floor3D = lazy(() => import("./Floor3D"));

export function Swarm({ agents, onStop, onStopIdle }: { agents: LiveAgent[]; onStop: (a: LiveAgent) => void; onStopIdle: () => void }) {
  const [layout, setLayout] = useStored<Layout>("swarm-layout", "office");
  const [names, setNames] = useStored<"on" | "off">("swarm-names", "off");
  const [pick, setPick] = useState<number | null>(null);
  const [hover, setHover] = useState<number | null>(null);
  const [at, setAt] = useState<{ x: number; y: number } | null>(null);
  useEffect(() => { const h = (e: KeyboardEvent) => e.key === "Escape" && setPick(null); window.addEventListener("keydown", h); return () => window.removeEventListener("keydown", h); }, []);
  const sel = agents.find((a) => a.pid === pick) ?? null;
  const tip = at && hover !== null ? agents.find((a) => a.pid === hover) : undefined;
  const count = (s: AgentState) => agents.filter((a) => a.state === s).length;
  const idle = agents.filter((a) => a.state === "idle");

  return (
    <section className={`card swm swm-${layout}`} aria-label="Swarm">
      <div className="swm-head">
        <div>
          <b>Swarm</b>
          <span className="swm-counts">
            {ORDER.map((s) => count(s) > 0 && <span key={s}><i className={`swm-dot st-${s}`} />{count(s)} {STATE[s].label.toLowerCase()}</span>)}
            {agents.length === 0 && <span className="faint">Nobody in yet</span>}
          </span>
        </div>
        <div className="acts">
          <label className="swm-names"><input type="checkbox" checked={names === "on"} onChange={(e) => setNames(e.target.checked ? "on" : "off")} />Names</label>
          <Seg value={layout} onChange={setLayout} options={LAYOUTS} />
        </div>
      </div>
      <div className="swm-body">
        <div className="swm-floor">
          {agents.length === 0 ? (
            <div className="swm-empty"><b>The floor is empty</b><p className="dim">Start Claude Code, Codex, Pi or OpenCode in a terminal and it takes a seat here within a few seconds.</p></div>
          ) : (
            <Suspense fallback={<div className="swm-empty"><p className="dim">Setting up the floor…</p></div>}>
              <Floor3D agents={agents} theme={layout} pick={pick} hover={hover} names={names === "on"} lounge={LOUNGE[layout]}
                onHover={(pid, p) => { setHover(pid); setAt(p ?? null); }} onPick={(pid) => setPick(pid === pick ? null : pid)} />
            </Suspense>
          )}
          {tip && at && (
            <div className="swm-tip" style={{ left: at.x + 14, top: at.y + 14 }}>
              <b>{name(tip)}</b>
              <span className={`swm-tip-l st-${tip.state}`}>{line(tip)}</span>
              <small className="faint">{STATE[tip.state].label} · {tip.project || "no folder"}{tip.cost !== null && ` · ${money(tip.cost)}`}</small>
            </div>
          )}
        </div>
        {sel ? <Inspector key={sel.pid} a={sel} onStop={onStop} onBack={() => setPick(null)} />
          : <Roster agents={agents} idle={idle} hover={hover} onHover={(pid) => { setHover(pid); setAt(null); }} onPick={setPick} onStopIdle={onStopIdle} />}
      </div>
    </section>
  );
}

// MARK: side panel

function Roster({ agents, idle, hover, onHover, onPick, onStopIdle }: {
  agents: LiveAgent[]; idle: LiveAgent[]; hover: number | null; onHover: (pid: number | null) => void; onPick: (pid: number) => void; onStopIdle: () => void;
}) {
  const cost = agents.reduce((s, x) => s + (x.cost ?? 0), 0);
  const failed = agents.reduce((s, x) => s + (x.activity?.errors ?? 0), 0);
  return (
    <aside className="swm-panel" aria-label="Agents">
      <dl className="swm-facts four">
        <div><dt>Running</dt><dd>{agents.length}</dd></div>
        <div><dt>Memory</dt><dd>{bytes(total(agents))}</dd></div>
        <div><dt>Spent</dt><dd>{money(cost)}</dd></div>
        <div><dt>Failed steps</dt><dd className={failed ? "bad" : ""}>{failed}</dd></div>
      </dl>
      {ORDER.map((st) => {
        const list = agents.filter((a) => a.state === st).sort((a, b) => (a.project || "").localeCompare(b.project || "") || a.pid - b.pid);
        if (!list.length) return null;
        return (
          <div key={st} className="swm-group">
            <h4><i className={`swm-dot st-${st}`} />{STATE[st].label}<span className="faint"> {list.length}</span>
              {st === "idle" && <button className="swm-link" onClick={onStopIdle} title="Stopping them frees memory. Session logs stay.">Stop all, frees {bytes(total(idle))}</button>}</h4>
            <ul className="swm-who">{list.map((a) => (
              <li key={a.pid}>
                <button className={a.pid === hover ? "hot" : ""} onClick={() => onPick(a.pid)} onMouseEnter={() => onHover(a.pid)} onMouseLeave={() => onHover(null)}>
                  <span className="swm-who-t"><b>{name(a)}</b><em className="faint">{a.project || "no folder"}</em></span>
                  <small className={st === "needs_input" ? "warn" : "faint"}>
                    {a.activity && st !== "needs_input" && st !== "idle" && <Ico name={KIND_ICON[a.activity.kind] ?? "tools"} size={11} still />}{line(a)}
                  </small>
                  {(!!a.activity?.errors || growing(a)) && <span className="swm-flags">
                    {!!a.activity?.errors && <i className="bad">{a.activity.errors} failed</i>}{growing(a) && <i className="warn">memory growing</i>}</span>}
                </button>
              </li>
            ))}</ul>
          </div>
        );
      })}
    </aside>
  );
}

function Inspector({ a, onStop, onBack }: { a: LiveAgent; onStop: (a: LiveAgent) => void; onBack: () => void }) {
  const [note, setNote] = useState<string | null>(null);
  useEffect(() => setNote(null), [a.pid]);
  const x = a.activity, st = STATE[a.state];
  const reveal = async () => {
    try { await call("traces", "reveal", { file: a.session_file }, () => ({})); setNote(null); } catch (e) { setNote(String(e)); }
  };
  return (
    <aside className="swm-panel" aria-label="Agent details">
      <button className="swm-back" onClick={onBack}><span aria-hidden="true">‹</span> All agents</button>
      <div className="swm-ph"><Tag tone={st.tone}>{st.label}</Tag><AgentLink name={a.kind} size={12} /></div>
      <h3>{a.session_file ? <SessionLink file={a.session_file}>{name(a)}</SessionLink> : name(a)}</h3>
      <small className="faint swm-where">
        {a.cwd && <span title={a.cwd}>{a.project ? <Go to={projectHref(a.project)}>{folder(a.cwd)}</Go> : folder(a.cwd)}</span>}
        {a.git && <span className="mono">{a.git.branch}</span>}
      </small>

      {a.state === "needs_input" && (
        <div className="swm-ask-box">
          <b>{x?.ask ? "It asks" : "It wants to"}</b>
          <p>{x?.ask ?? x?.doing ?? "Go on: it stopped on a question or a permission."}</p>
          {!x?.ask && x?.target && <code>{x.target}</code>}
          <small>Answer it in the terminal or app where it runs. It turns back to working a few seconds later.</small>
        </div>
      )}
      {a.state !== "needs_input" && x && (x.doing || x.reply) && (
        <div className="swm-now">
          <b>{a.state === "idle" ? "Last thing it did" : "Now"}</b>
          {a.state === "idle" && x.reply ? <p>{x.reply}</p> : <p className="with-ico"><Ico name={KIND_ICON[x.kind] ?? "tools"} size={14} still />{x.doing}</p>}
          {a.state !== "idle" && x.target && <code>{x.target}</code>}
        </div>
      )}
      {(x?.prompt || a.title) && <div className="swm-asked"><b>{x?.prompt ? "You asked" : "The session started with"}</b><p>{x?.prompt ?? a.title}</p></div>}

      {x && x.recent.length > 0 && (
        <div>
          <h4>Last steps</h4>
          <ol className="swm-steps">{[...x.recent].reverse().map((s, i) => (
            <li key={i} className={s.failed ? "bad" : ""}><Ico name={KIND_ICON[s.kind] ?? "tools"} size={13} still /><span>{s.title}{s.target && <small className="mono">{s.target}</small>}</span>{s.failed && <em>failed</em>}</li>
          ))}</ol>
        </div>
      )}

      <dl className="swm-facts">
        <div><dt>Up</dt><dd>{duration(a.elapsed)}</dd></div>
        <div><dt>Last active</dt><dd>{a.last_event ? ago(a.last_event) : "—"}</dd></div>
        <div><dt>Steps this request</dt><dd>{x?.tools ?? "—"}{!!x?.errors && <span className="bad"> · {x.errors} failed</span>}</dd></div>
        <div><dt>Helpers out</dt><dd>{x?.helpers ?? 0}</dd></div>
        <div><dt>Memory</dt><dd className={growing(a) ? "warn" : ""}>{bytes(a.rss)}{growing(a) && " · growing"}</dd></div>
        <div><dt>CPU</dt><dd>{Math.round(a.cpu)}%</dd></div>
        <div><dt>Cost</dt><dd>{a.cost === null ? "—" : money(a.cost)}</dd></div>
        <div><dt>Git</dt><dd>{a.git ? <span className={a.git.tone === "green" ? "ok" : a.git.tone === "red" ? "bad" : "warn"}>{a.git.summary}</span> : "—"}</dd></div>
      </dl>

      {note && <p className="bad swm-note" role="status">{note}</p>}
      <div className="swm-acts">
        {a.session_file && <Btn primary icon="trace" onClick={() => navigate(sessionHref(a.session_file!))}>Open trace</Btn>}
        {a.session_file && <Btn icon="folder" onClick={reveal}>Show log</Btn>}
        <Btn icon="stop" onClick={() => onStop(a)} title={`Stop process ${a.pid}`}>Stop</Btn>
      </div>
    </aside>
  );
}
