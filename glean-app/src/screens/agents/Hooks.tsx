import { Btn, Card, Drawer, Page, StatStrip, Table, Tag, useLoad, type Col } from "../../kit";
import { call } from "../../api";
import { loadHooks, num, tilde, type HookRow } from "./data";
import { AgentLink, Go as Link, href, useParam } from "../../links";

export function Hooks() {
  const state = useLoad(() => loadHooks(), []);
  const [hook, setHook] = useParam("hook"); // the command; a link may carry only its first 70 characters
  return (
    <Page title="Hooks" subtitle="Commands that run around an agent's tool use" state={state}>
      {(d) => {
        const cols: Col<HookRow>[] = [
          { id: "c", label: "Command", render: (r) => <span className="mono ag-cmd" title={r.hook.command}><Link to={href("agents", "hooks", { hook: r.hook.command })}>{r.hook.command}</Link></span> },
          { id: "a", label: "Agent", render: (r) => <AgentLink name={r.hook.agent} id={r.hook.agent_id} /> },
          { id: "e", label: "Runs when", sort: (a, b) => a.hook.event.localeCompare(b.hook.event), render: (r) => <>{r.hook.event}{r.hook.kind !== "command" && <> <Tag>{r.hook.kind}</Tag></>}</> },
          { id: "m", label: "Matches", render: (r) => <span className="dim">{r.hook.matcher || "Everything"}</span> },
          { id: "r", label: "Runs", align: "right", render: (r) => r.runs == null ? "–" : num(r.runs) },
          { id: "f", label: "Failed", align: "right", sort: (a, b) => a.failed - b.failed, render: (r) => r.failed > 0 ? <span className="ag-bad">{num(r.failed)}</span> : <span className="dim">{num(r.failed)}</span> },
        ];
        const key = (r: HookRow) => `${r.hook.agent_id}|${r.hook.event}|${r.hook.matcher}|${r.hook.command}`;
        const mine = hook ? d.hooks.filter((r) => r.hook.command.startsWith(hook)) : [];
        const files = Array.from(new Set(d.hooks.map((h) => h.hook.source)));
        const rate = new Intl.NumberFormat(undefined, { style: "percent", maximumFractionDigits: 1 }).format(d.fail_rate);
        return (
          <>
            <StatStrip stats={[
              { label: "Hooks set up", value: num(d.hooks.length), note: `${new Set(d.hooks.map((h) => h.hook.agent)).size || 0} agent${new Set(d.hooks.map((h) => h.hook.agent)).size === 1 ? "" : "s"}` },
              { label: `Runs in ${d.days} days`, value: num(d.runs), note: "hooks that run when the agent stops" },
              { label: "Failures", value: num(d.failures), note: d.runs > 0 ? `${rate} of runs` : "no runs logged" },
            ]} />
            <Card><Table cols={cols} rows={d.hooks} rowKey={key} onRow={(r) => setHook(r.hook.command)} selected={mine[0] ? key(mine[0]) : null} empty="No hooks in ~/.claude/settings.json. Hooks are commands an agent runs before or after a tool, for example a formatter after every edit." /></Card>
            <div className="acts">
              {files.map((f) => <Btn icon="folder" key={f} onClick={() => call("settings", "reveal", { path: f }, () => ({}))} title={f}>Show {tilde(f)}</Btn>)}
              <span className="dim">Run counts are logged only for hooks that fire when the agent stops. Others show a dash.</span>
            </div>
            <Drawer open={!!hook} onClose={() => setHook(null)} title="Hook">
              {mine.length === 0 && <p className="dim">No hook with this command is set up now.</p>}
              {mine.map((r) => <Card pad key={key(r)}>
                <pre className="ag-code">{r.hook.command}</pre>
                <dl className="kv">
                  <dt>Agent</dt><dd><AgentLink name={r.hook.agent} id={r.hook.agent_id} /></dd>
                  <dt>Runs when</dt><dd>{r.hook.event}</dd>
                  <dt>Matches</dt><dd>{r.hook.matcher || "Everything"}</dd>
                  <dt>Runs, {d.days} days</dt><dd>{r.runs == null ? "Not logged" : num(r.runs)}</dd>
                  <dt>Failed</dt><dd>{num(r.failed)}</dd>
                  <dt>Set up in</dt><dd className="mono">{tilde(r.hook.source)}</dd>
                </dl>
                <div className="acts"><Btn icon="folder" onClick={() => call("settings", "reveal", { path: r.hook.source }, () => ({}))}>Show settings file</Btn></div>
              </Card>)}
            </Drawer>
          </>
        );
      }}
    </Page>
  );
}
