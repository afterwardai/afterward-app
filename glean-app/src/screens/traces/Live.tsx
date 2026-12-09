// Agents running right now, the ones waiting on you first, with what you can do about each.
import { useState } from "react";
import { Ico } from "../../icons";
import { Btn, Card, CardHead, Confirm, Page, Seg, Tag, useLoad } from "../../kit";
import { call } from "../../api";
import { ago, bytes } from "../../format";
import { duration, money } from "./fmt";
import { tr } from "./api";
import { sampleLive } from "./sample";
import { Meter } from "./parts";
import { Swimlanes } from "./Swimlanes";
import { AgentLink, Go, navigate, ProjectLink, projectHref, SessionLink, sessionHref } from "../../links";
import type { AgentState, Live, LiveAgent } from "./types";

const GROUPS: { state: AgentState; label: string; hint: string; tone?: "green" | "amber" | "blue" }[] = [
  { state: "needs_input", label: "Waiting for you", hint: "Stopped on a question or a permission", tone: "amber" },
  { state: "working", label: "Working", hint: "Writing or running something", tone: "blue" },
  { state: "idle", label: "Idle", hint: "Finished its last reply" },
  { state: "unknown", label: "Running", hint: "This agent does not say what it is doing" },
];

/** A folder in few words: the last two parts, or the project and its worktree. */
function folder(cwd: string): string {
  const tree = cwd.match(/([^/]+)\/\.(?:claude\/)?worktrees\/([^/]+)/);
  if (tree) return `${tree[1]}, worktree ${tree[2]}`;
  const parts = cwd.replace(/^\/(Users|home)\/[^/]+/, "~").split("/").filter(Boolean);
  return parts.slice(-2).join("/");
}
const name = (a: LiveAgent) => a.title ?? `${a.kind} in ${a.cwd ? folder(a.cwd) : "no folder"}`;
const growing = (a: LiveAgent) => {
  const first = a.memory[0]?.[1], last = a.memory[a.memory.length - 1]?.[1];
  return !!first && !!last && last > first * 1.5 && last - first > 300e6;
};
const total = (list: LiveAgent[]) => list.reduce((s, a) => s + a.rss, 0);

interface Ask { title: string; body: string; targets: { pid: number; label: string }[] }

export function LivePage() {
  const [view, setView] = useState("timeline");
  const [gone, setGone] = useState<number[]>([]);
  const [ask, setAsk] = useState<Ask | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const state = useLoad(() => tr<Live>("live", { record: true }, sampleLive), [], 3000);

  const stop = async (targets: Ask["targets"]) => {
    setAsk(null);
    const failed: string[] = [], done: number[] = [];
    for (const t of targets) {
      try { await call("agents", "stop", { pid: t.pid, confirm: true }, () => ({})); done.push(t.pid); }
      catch (e) { failed.push(`${t.label}: ${e}`); }
    }
    setGone((g) => [...g, ...done]);
    setNote(failed.length ? `Could not stop ${failed.join(". ")}` : `Asked ${done.length === 1 ? targets[0].label : `${done.length} processes`} to stop.`);
    state.reload();
  };
  const askOne = (a: LiveAgent) => setAsk({ title: "Stop this agent?", targets: [{ pid: a.pid, label: name(a) }],
    body: `${name(a)}, process ${a.pid}. Anything it has not saved is lost. Its session log stays, so you can resume it.` });

  return (
    <Page title="Live" subtitle="What is running now, and what ran before it" state={state}
      actions={<><Seg value={view} onChange={setView} options={[{ id: "timeline", label: "Timeline" }, { id: "list", label: "Running only" }]} /><Btn icon="refresh" onClick={state.reload}>Refresh</Btn></>}>
      {(l) => {
        const agents = l.agents.filter((a) => !gone.includes(a.pid));
        const mcp = l.mcp.filter((a) => !gone.includes(a.pid));
        const idle = agents.filter((a) => a.state === "idle");
        const swapping = l.machine.swap_used > 4e9;
        const full = l.machine.memory_used / Math.max(l.machine.memory_total, 1);
        return (
          <>
            <div className="tr-machine">
              <Card pad><span className="faint with-ico"><Ico name="agents" size={14} />Agents</span><span className="fig">{agents.length}</span><span className="dim">{bytes(total(agents))} of memory between them</span></Card>
              <Card pad><span className="faint with-ico"><Ico name="memory" size={14} />Memory in use</span><span className="fig">{bytes(l.machine.memory_used)}</span><Meter value={full} bad={full > 0.9} /><span className="dim">of {bytes(l.machine.memory_total)}</span></Card>
              <Card pad><span className="faint with-ico"><Ico name="disk" size={14} />Swap</span><span className="fig">{bytes(l.machine.swap_used)}</span><span className={swapping ? "warn" : "dim"}>{swapping ? "Heavy swapping slows everything" : "Fine"}</span></Card>
            </div>
            {note && <div className="sample" role="status">{note}</div>}
            {idle.length > 0 && (swapping || idle.length > 2) && (
              <Card pad className="lv-free">
                <span><b>{idle.length} idle {idle.length === 1 ? "agent holds" : "agents hold"} {bytes(total(idle))}</b><span className="dim">Stopping them frees memory. Session logs stay.</span></span>
                <Btn onClick={() => setAsk({ title: `Stop ${idle.length} idle ${idle.length === 1 ? "agent" : "agents"}?`, targets: idle.map((a) => ({ pid: a.pid, label: name(a) })),
                  body: `${idle.map(name).join(", ")}. Idle is read from each session log, so check the list. Anything not saved is lost.` })}>Stop idle agents</Btn>
              </Card>
            )}
            {view === "timeline" && <Swimlanes agents={agents} onStop={askOne} />}
            {view === "list" && agents.length === 0 && <Card pad><b>No agents running</b><p className="dim">Start Claude Code, Codex, Pi or OpenCode in a terminal and it shows up here within a few seconds.</p></Card>}
            {view === "list" && GROUPS.map((g) => {
              const rows = agents.filter((a) => a.state === g.state);
              if (!rows.length) return null;
              return (
                <Card key={g.state}>
                  <CardHead title={<>{g.label} <Tag tone={g.tone}>{rows.length}</Tag></>} right={g.hint} />
                  {rows.map((a) => <Row key={a.pid} a={a} onStop={() => askOne(a)} />)}
                </Card>
              );
            })}
            <div className="two">
              <Mcp list={mcp} onStop={setAsk} />
              <Card><CardHead title="Dev processes" right="by app" />
                {l.groups.length === 0 ? <p className="empty tr-pad">No dev tools running.</p> : (
                  <div className="tbl-wrap"><table className="tbl"><thead><tr><th>Name</th><th className="right">Processes</th><th className="right">CPU</th><th className="right">Memory</th></tr></thead>
                    <tbody>{l.groups.map((g) => <tr key={g.name}><td><b><AgentLink name={g.name} /></b></td><td className="right dim">{g.processes}</td><td className="right">{Math.round(g.cpu)}%</td><td className="right">{bytes(g.rss)}</td></tr>)}</tbody></table></div>)}
              </Card>
            </div>
            <Confirm open={!!ask} title={ask?.title ?? ""} body={ask?.body} confirm="Stop" onCancel={() => setAsk(null)} onConfirm={() => ask && stop(ask.targets)} />
          </>
        );
      }}
    </Page>
  );
}

function Row({ a, onStop }: { a: LiveAgent; onStop: () => void }) {
  return (
    <div className="row lv-row">
      <div className="lv-main">
        <b title={a.title ?? a.command}><SessionLink file={a.session_file ?? ""}>{name(a)}</SessionLink></b>
        <small className="faint">
          <AgentLink name={a.kind} size={12} />
          {a.cwd && <span title={a.cwd}>{a.project ? <Go to={projectHref(a.project)} title={`Sessions in ${a.project}`}>{folder(a.cwd)}</Go> : folder(a.cwd)}</span>}
          <span>up {duration(a.elapsed)}</span>
          {a.last_event && <span>active {ago(a.last_event)}</span>}
        </small>
      </div>
      <div className="lv-tags">
        {a.git && <Tag tone={a.git.tone === "green" ? "green" : a.git.tone === "red" ? "red" : "amber"}>{a.git.summary}</Tag>}
        {growing(a) && <Tag tone="amber">Memory growing</Tag>}
      </div>
      <span className="lv-num" title="Memory"><b>{bytes(a.rss)}</b><small className="faint">{Math.round(a.cpu)}% CPU</small></span>
      <span className="lv-num" title="Estimated cost of this session"><b>{a.cost === null ? "—" : money(a.cost)}</b><small className="faint">cost</small></span>
      <span className="lv-act">
        {a.session_file ? <Btn onClick={() => navigate(sessionHref(a.session_file!))}>Open trace</Btn> : <span />}
        <Btn onClick={onStop} title={`Stop process ${a.pid}`}>Stop</Btn>
      </span>
    </div>
  );
}

function Mcp({ list, onStop }: { list: LiveAgent[]; onStop: (a: Ask) => void }) {
  const by = new Map<string, LiveAgent[]>();
  for (const m of list) { const k = m.name || m.command; by.set(k, [...(by.get(k) ?? []), m]); }
  const rows = [...by.entries()].sort((a, b) => total(b[1]) - total(a[1]));
  const left = list.filter((m) => m.orphaned);
  const stopLeft = () => onStop({ title: `Stop ${left.length} left behind?`, targets: left.map((m) => ({ pid: m.pid, label: m.name })),
    body: `${left.map((m) => `${m.name} (${m.pid})`).join(", ")}. The program that started them has ended. If one is a service you run on purpose, keep it.` });
  return (
    <Card>
      <CardHead title="MCP servers" right={left.length ? <Btn onClick={stopLeft}>Stop {left.length} left behind</Btn> : `${list.length} running, ${bytes(total(list))}`} />
      {rows.length === 0 && <p className="empty tr-pad">No MCP servers running.</p>}
      {rows.map(([key, ms]) => {
        const projects = [...new Set(ms.map((m) => m.project).filter(Boolean))];
        const orphans = ms.filter((m) => m.orphaned).length;
        return (
          <div className="row lv-mcp" key={key}>
            <span className="grow" title={ms[0].command}><b>{key}{ms.length > 1 && <span className="faint"> ×{ms.length}</span>}</b>
              <small className="faint">{projects.length ? projects.slice(0, 3).map((p, i) => <span key={p}>{i > 0 && ", "}<ProjectLink name={p} /></span>) : "no folder"}{projects.length > 3 && ` and ${projects.length - 3} more`}</small></span>
            {orphans > 0 && <Tag tone="amber">{orphans} left behind</Tag>}
            <span className="dim lv-size">{bytes(total(ms))}</span>
          </div>
        );
      })}
    </Card>
  );
}
