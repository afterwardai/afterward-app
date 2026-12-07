import { Ico } from "../../icons";
// Agents running right now: what each is doing, how heavy it is, and what else is eating the machine.
import { Btn, Card, CardHead, Page, Tag, useLoad } from "../../kit";
import { Spark } from "../../Spark";
import { ago, bytes } from "../../format";
import { duration, money, shortPath } from "./fmt";
import { tr } from "./api";
import { sampleLive } from "./sample";
import { Meter } from "./parts";
import { AgentLink, Go, ProjectLink, projectHref, SessionLink } from "../../links";
import type { AgentState, Live, LiveAgent } from "./types";

const STATE: Record<AgentState, { label: string; tone?: "green" | "amber" | "blue" }> = {
  working: { label: "Working", tone: "blue" }, needs_input: { label: "Needs input", tone: "amber" }, idle: { label: "Idle" }, unknown: { label: "Running" },
};

export function LivePage() {
  const state = useLoad(() => tr<Live>("live", { record: true }, sampleLive), [], 3000);
  return (
    <Page title="Live" subtitle="Agent processes on this Mac, refreshed every few seconds" state={state}
      actions={<Btn icon="refresh" onClick={state.reload}>Refresh</Btn>}>
      {(l) => (
        <>
          <div className="tr-machine">
            <Card pad><span className="faint with-ico"><Ico name="agents" size={14} />Agents</span><span className="fig">{l.agents.length}</span><span className="dim">{l.working} working, {l.needs_input} need you</span></Card>
            <Card pad><span className="faint with-ico"><Ico name="memory" size={14} />Memory in use</span><span className="fig">{bytes(l.machine.memory_used)}</span><Meter value={l.machine.memory_total ? l.machine.memory_used / l.machine.memory_total : 0} bad={l.machine.memory_used / Math.max(l.machine.memory_total, 1) > 0.9} /><span className="dim">of {bytes(l.machine.memory_total)}</span></Card>
            <Card pad><span className="faint with-ico"><Ico name="disk" size={14} />Swap</span><span className="fig">{bytes(l.machine.swap_used)}</span><span className={l.machine.swap_used > 4e9 ? "warn" : "dim"}>{l.machine.swap_used > 4e9 ? "Heavy swapping slows everything" : "Fine"}</span></Card>
          </div>
          {l.agents.length === 0
            ? <Card pad><b>No agents running</b><p className="dim">Start Claude Code, Codex or Pi in a terminal and it shows up here within a few seconds.</p></Card>
            : <div className="tr-agents">{l.agents.map((a) => <AgentCard key={a.pid} a={a} />)}</div>}
          <div className="two">
            <Card><CardHead title="MCP servers" right={<span className="faint">{l.mcp.length}</span>} />
              {l.mcp.length === 0 ? <p className="empty tr-pad">No MCP servers running.</p> : (
                <div className="tbl-wrap"><table className="tbl"><tbody>{l.mcp.map((m) => (
                  <tr key={m.pid}><td><b className="tr-clip" title={m.command}>{m.command}</b><small className="faint">{m.project ? <ProjectLink name={m.project} /> : "no folder"} · pid {m.pid}</small></td>
                    <td>{m.orphaned && <Tag tone="amber">Orphaned</Tag>}</td><td className="right dim">{bytes(m.rss)}</td></tr>))}</tbody></table></div>)}
            </Card>
            <Card><CardHead title="Dev processes" right={<span className="faint">by app</span>} />
              {l.groups.length === 0 ? <p className="empty tr-pad">No dev tools running.</p> : (
                <div className="tbl-wrap"><table className="tbl"><thead><tr><th>Name</th><th className="right">Processes</th><th className="right">CPU</th><th className="right">Memory</th></tr></thead>
                  <tbody>{l.groups.map((g) => <tr key={g.name}><td><b><AgentLink name={g.name} /></b></td><td className="right dim">{g.processes}</td><td className="right">{Math.round(g.cpu)}%</td><td className="right">{bytes(g.rss)}</td></tr>)}</tbody></table></div>)}
            </Card>
          </div>
        </>
      )}
    </Page>
  );
}

function AgentCard({ a }: { a: LiveAgent }) {
  const s = STATE[a.state] ?? STATE.unknown;
  return (
    <Card pad className="tr-agent">
      <div className="tr-agent-h"><Tag tone={s.tone}>{s.label}</Tag><b className="tr-clip" title={a.title ?? a.command}><SessionLink file={a.session_file ?? ""}>{a.title ?? a.command}</SessionLink></b></div>
      <div className="dim tr-clip" title={a.cwd ?? ""}><AgentLink name={a.kind} size={12} /> · {a.project ? <Go to={projectHref(a.project)} title={`Sessions in ${a.project}`}>{a.cwd ? shortPath(a.cwd) : a.project}</Go> : a.cwd ? shortPath(a.cwd) : "no folder"} · up {duration(a.elapsed)}</div>
      <div className="tr-agent-stats">
        <span><span className="faint">CPU</span>{Math.round(a.cpu)}%</span>
        <span><span className="faint">Memory</span>{bytes(a.rss)}</span>
        {a.cost !== null && <span><span className="faint">Cost</span>{money(a.cost)}</span>}
        {a.last_event && <span><span className="faint">Last activity</span>{ago(a.last_event)}</span>}
      </div>
      {a.memory.length > 1 && <div className="tr-agent-spark" title="Memory over the last few minutes"><Spark values={a.memory.map((m) => m[1])} color="var(--ink-spark)" /></div>}
      {a.git && <div><Tag tone={a.git.tone === "green" ? "green" : a.git.tone === "red" ? "red" : "amber"}>{a.git.summary}</Tag> <span className="faint">{a.git.branch}</span></div>}
    </Card>
  );
}
