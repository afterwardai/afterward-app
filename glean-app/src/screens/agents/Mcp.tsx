import { Card, Page, StatStrip, Table, Tag, useLoad, type Col } from "../../kit";
import { loadMcp, num, tilde, type McpRow } from "./data";

export function Mcp() {
  const state = useLoad(() => loadMcp(), []);
  return (
    <Page title="MCP servers" subtitle="What each server adds to every session, and whether it is used" state={state}>
      {(d) => {
        const cols: Col<McpRow>[] = [
          { id: "n", label: "Server", sort: (a, b) => a.server.name.localeCompare(b.server.name), render: (r) => <div className="ag-name"><b>{r.server.name}</b><small>{r.server.kind}{r.server.target ? ` · ${r.server.target}` : ""}</small></div> },
          { id: "a", label: "Agent", sort: (a, b) => a.server.agent.localeCompare(b.server.agent), render: (r) => r.server.agent },
          { id: "w", label: "Where", render: (r) => <span className="dim" title={tilde(r.server.source)}>{r.server.scope}</span> },
          { id: "c", label: `Calls, ${d.days} days`, align: "right", sort: (a, b) => (a.calls ?? -1) - (b.calls ?? -1), render: (r) => r.calls == null ? "–" : num(r.calls) },
          { id: "t", label: "Tools seen", align: "right", render: (r) => r.tools_seen == null ? "–" : num(r.tools_seen) },
          { id: "s", label: "Status", render: (r) => !r.measured ? <Tag>Not measured</Tag> : r.calls === 0 ? <Tag tone="amber">{`Unused in ${d.days} days`}</Tag> : <Tag tone="blue">In use</Tag> },
        ];
        const agents = d.agents;
        return (
          <>
            <StatStrip stats={[
              { label: "Servers set up", value: num(d.servers.length), note: `${num(agents)} agent${agents === 1 ? "" : "s"}` },
              { label: `Calls in ${d.days} days`, value: num(d.calls), note: `from ${num(d.sessions)} Claude Code sessions` },
              { label: "Servers used", value: num(d.servers_used), note: d.servers_used_unconfigured ? `${num(d.servers_used_unconfigured)} no longer set up` : "all still set up" },
              { label: "Never called", value: num(d.never_called.length), note: d.never_called.slice(0, 2).join(", ") || "every server was used" },
            ]} />
            <Card><Table cols={cols} rows={d.servers} rowKey={(r) => `${r.server.agent_id}|${r.server.name}|${r.server.scope}`} empty="No MCP servers are set up in Claude Code, Codex, Cursor, Gemini CLI or OpenCode." /></Card>
            <Card pad>
              <b>What a server adds to context</b>
              <p className="dim">{d.context_note}</p>
              <p className="dim">Read from <span className="mono">~/.claude.json</span>, <span className="mono">~/.codex/config.toml</span> and the other agents' own files. Only the program or host is shown, never arguments or keys. To remove a server, use the agent's own command, for example <span className="mono">claude mcp remove &lt;name&gt;</span>. Calls are counted for Claude Code only.</p>
            </Card>
          </>
        );
      }}
    </Page>
  );
}
