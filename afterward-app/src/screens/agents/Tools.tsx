import { Fragment, useEffect, useState } from "react";
import { ToolLogo } from "../../brand";
import { Bar, Btn, Card, CardHead, Confirm, Drawer, Page, Seg, StatStrip, Table, Tag, useLoad, type Col } from "../../kit";
import { call } from "../../api";
import { bytes } from "../../format";
import { base, cpu, dur, loadRunning, loadTools, money, num, tilde, type Detection, type Proc, type ToolRow } from "./data";
import { AgentLink, Go as Link, href, ProjectLink, projectHref, useParam } from "../../links";

type Go = (area: string, page?: string) => void;

export function Tools({ go }: { go: Go }) {
  const [view, setView] = useState<"fleet" | "detect">("fleet");
  const [pick, setPick] = useParam("agent"); // in the address, so an agent's name anywhere opens it here
  const [stopping, setStopping] = useState<{ p: Proc; force: boolean } | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const tools = useLoad(() => loadTools(), []);
  const live = useLoad(() => loadRunning(), [], 5000);
  // Version checks run each tool's --version, which is slow, so they come after first paint.
  const [versions, setVersions] = useState<Record<string, string | null>>({});
  useEffect(() => {
    if (!tools.data) return;
    let off = false;
    call<Record<string, string | null>>("agents", "versions", undefined, () => ({})).then((r) => { if (!off) setVersions(r.data); }).catch(() => {});
    return () => { off = true; };
  }, [tools.data]);
  const procs = live.data ?? tools.data?.running ?? [];

  const doStop = async () => {
    if (!stopping) return;
    try { await call("agents", "stop", { pid: stopping.p.pid, force: stopping.force, confirm: true }, () => ({})); setErr(null); }
    catch (e) { setErr(String(e)); }
    setStopping(null); setTimeout(live.reload, 600);
  };

  return (
    <Page title="Agents" subtitle="Every agent on this Mac" state={tools}
      actions={<Seg value={view} onChange={(v) => { setPick(null); setView(v); }} options={[{ id: "fleet", label: "Fleet" }, { id: "detect", label: "Detect and choose tools" }]} />}>
      {(d) => view === "detect" && !pick ? <Detect d={d.tools.map((t) => ({ ...t, version: t.version ?? versions[t.id] ?? null }) as Detection).concat(d.not_found)} onSaved={tools.reload} onAgain={() => { tools.reload(); }} /> : (
        <>
          <Fleet rows={d.tools.map((t) => ({ ...t, version: t.version ?? versions[t.id] ?? null }))} procs={procs} pick={pick} setPick={setPick} sample={tools.sample} go={go} reload={tools.reload} onStop={(p, force) => setStopping({ p, force })} err={err} />
          <Confirm open={!!stopping} title={`${stopping?.force ? "Force quit" : "Stop"} ${stopping?.p.label ?? "process"}?`} confirm={stopping?.force ? "Force quit" : "Stop"}
            body={<>{stopping?.p.cwd ? base(stopping.p.cwd) : `pid ${stopping?.p.pid}`}. Unsaved agent work in this session will be lost.</>}
            onCancel={() => setStopping(null)} onConfirm={doStop} />
        </>
      )}
    </Page>
  );
}

function Fleet({ rows, procs, pick, setPick, go, reload, onStop, err }: { rows: ToolRow[]; procs: Proc[]; pick: string | null; setPick: (id: string | null) => void; sample: boolean; go: Go; reload: () => void; onStop: (p: Proc, force: boolean) => void; err: string | null }) {
  const agents = procs.filter((p) => p.kind !== "mcp");
  const mcp = procs.filter((p) => p.kind === "mcp");
  const orphaned = mcp.filter((p) => p.orphaned).length;
  const toggle = async (r: ToolRow, on: boolean) => {
    const ids = rows.filter((x) => (x.id === r.id ? on : x.enabled)).map((x) => x.id);
    await call("settings", "set_tools", { enabled: ids }, () => ({}));
    reload();
  };
  const cols: Col<ToolRow>[] = [
    { id: "name", label: "Agent", sort: (a, b) => a.name.localeCompare(b.name), render: (r) => <div className="with-logo"><ToolLogo id={r.id} name={r.name} size={24} /><div className="ag-name"><b><Link to={href("agents", "tools", { agent: r.id })}>{r.name}</Link></b><small>{r.blurb}</small></div></div> },
    { id: "state", label: "State", render: (r) => r.running > 0 ? <Tag tone="blue">Active</Tag> : <Tag>Idle</Tag> },
    { id: "ver", label: "Version", render: (r) => <span className="mono">{r.version ?? "—"}</span> },
    { id: "run", label: "Running", align: "right", sort: (a, b) => a.running - b.running, render: (r) => num(r.running) },
    { id: "spend", label: "Spend today", align: "right", render: (r) => r.spend_today == null ? <span className="faint" title="Spend appears once Cost can be read from your session logs">—</span> : money(r.spend_today) },
    { id: "bud", label: "Daily budget", render: (r) => r.daily_budget ? <div className="ag-bud"><small className="dim">{r.spend_today == null ? `limit ${money(r.daily_budget)}` : `${money(r.spend_today)} of ${money(r.daily_budget)}`}</small>{r.spend_today != null && <Bar value={r.spend_today / r.daily_budget} tone={r.spend_today / r.daily_budget > .8 ? "amber" : undefined} />}</div> : <span className="dim">No budget</span> },
    { id: "on", label: "On", render: (r) => <label className="ag-check" onClick={(e) => e.stopPropagation()}><input type="checkbox" checked={r.enabled} onChange={(e) => toggle(r, e.target.checked)} aria-label={`Include ${r.name} in totals`} /></label> },
  ];
  const sel = rows.find((r) => r.id === pick) ?? null;
  return (
    <>
      <StatStrip stats={[
        { label: "Running agents", value: num(agents.length), note: `${rows.filter((r) => r.running > 0).length} of ${rows.length} agents` },
        { label: "Working now", value: num(agents.filter((p) => p.state === "working").length), note: "using CPU or running commands" },
        { label: "Memory", value: bytes(agents.reduce((a, p) => a + p.rss, 0)), note: "right now" },
        { label: "MCP servers", value: num(mcp.length), note: orphaned ? `${num(orphaned)} orphaned` : "none orphaned" },
      ]} />
      {err && <div className="sample" role="alert">{err}</div>}
      <Card className="ag-fleet">
        <Table cols={cols} rows={rows} rowKey={(r) => r.id} onRow={(r) => setPick(r.id)} selected={pick} empty="No agents found yet. Open Detect and choose tools to look again." />
      </Card>
      <Running procs={procs} onStop={onStop} />
      <Drawer open={!!pick && !sel} onClose={() => setPick(null)} title="Not found"><p className="dim">This agent was not detected on this Mac. Use Detect and choose tools to look again.</p></Drawer>
      <Detail row={sel} procs={procs} onClose={() => setPick(null)} go={go} onStop={onStop} />
    </>
  );
}

function Running({ procs, onStop }: { procs: Proc[]; onStop: (p: Proc, force: boolean) => void }) {
  const cols: Col<Proc>[] = [
    { id: "a", label: "Process", render: (p) => <div className="ag-name"><b>{p.kind === "mcp" ? <Link to={href("agents", "mcp")} title="All MCP servers">{p.label}</Link> : <AgentLink name={p.label} id={p.kind} />}{p.orphaned && <> <Tag tone="amber">Orphaned</Tag></>}</b><small className="mono" title={p.command}>{p.cwd ? <Link to={projectHref(base(p.cwd))} title={`Sessions in ${base(p.cwd)}`}>{tilde(p.cwd)}</Link> : p.command.slice(0, 60)}</small></div> },
    { id: "s", label: "State", render: (p) => p.kind === "mcp" ? <span className="dim">Server</span> : p.state === "working" ? <Tag tone="blue">Working</Tag> : <Tag>Idle</Tag> },
    { id: "c", label: "CPU", align: "right", sort: (a, b) => a.cpu - b.cpu, render: (p) => cpu(p.cpu) },
    { id: "m", label: "Memory", align: "right", sort: (a, b) => a.rss - b.rss, render: (p) => bytes(p.rss) },
    { id: "u", label: "Uptime", align: "right", sort: (a, b) => a.elapsed_secs - b.elapsed_secs, render: (p) => dur(p.elapsed_secs) },
    { id: "x", label: "", align: "right", render: (p) => <span className="acts"><Btn icon="stop" onClick={() => onStop(p, false)} title="Stop (SIGTERM)">Stop</Btn></span> },
  ];
  return (
    <Card>
      <CardHead title="Running now" right={`${num(procs.length)} process${procs.length === 1 ? "" : "es"}`} />
      <Table cols={cols} rows={procs} rowKey={(p) => String(p.pid)} empty="No coding agents or MCP servers are running." />
    </Card>
  );
}

function Detail({ row, procs, onClose, go, onStop }: { row: ToolRow | null; procs: Proc[]; onClose: () => void; go: Go; onStop: (p: Proc, force: boolean) => void }) {
  const detail = useLoad(() => row ? call<{ skills: { name: string; verdict: string }[]; mcp: { name: string; scope: string }[]; hooks: { event: string; command: string }[] }>("agents", "tool_detail", { id: row.id }, () => ({ skills: [{ name: "code-review", verdict: "safe" }], mcp: [{ name: "github", scope: "All projects" }], hooks: [] })) : Promise.resolve({ data: null as never, sample: false }), [row?.id]);
  const mine = procs.filter((p) => row && p.kind === row.id);
  const reveal = (p: string) => call("settings", "reveal", { path: p }, () => ({}));
  const d = detail.data;
  return (
    <Drawer open={!!row} onClose={onClose} title={row?.name ?? ""}>
      {row && <>
        <p className="dim">{row.blurb}</p>
        <div className="acts">{row.running > 0 ? <Tag tone="blue">{row.running} running</Tag> : <Tag>Idle</Tag>}{row.version && <Tag>{row.version}</Tag>}{!row.enabled && <Tag tone="amber">Left out of totals</Tag>}</div>
        <dl className="kv">
          <dt>Found</dt><dd>{row.evidence || "—"}</dd>
          {row.data_path && <><dt>Data</dt><dd className="mono">{tilde(row.data_path)}</dd></>}
          <dt>Features</dt><dd>{row.capabilities.join(", ")}</dd>
          {row.running > 0 && <><dt>Memory</dt><dd>{bytes(row.rss)}</dd></>}
        </dl>
        {row.note && <p className="dim">{row.note}</p>}
        <Card>
          <CardHead title="Config files" />
          {row.config_paths.length === 0 ? <p className="empty">No settings files found for {row.name}.</p> : row.config_paths.map((p) => (
            <div className="row" key={p}><span className="grow mono ag-path" title={p}>{tilde(p)}</span><Btn icon="folder" onClick={() => reveal(p)}>Show</Btn></div>))}
        </Card>
        <Card>
          <CardHead title="Set up" />
          <div className="row"><span className="grow">Skills</span><span>{d ? num(d.skills.length) : "…"}</span><Btn onClick={() => go("agents", "skills")}>See skills</Btn></div>
          <div className="row"><span className="grow">MCP servers{d && d.mcp.length > 0 ? ": " : ""}{d?.mcp.slice(0, 3).map((m, i) => <Fragment key={m.name + m.scope}>{i > 0 && ", "}<Link to={href("agents", "mcp", { server: m.name })}>{m.name}</Link></Fragment>)}{d && d.mcp.length > 3 ? "…" : ""}</span><span>{d ? num(d.mcp.length) : "…"}</span><Btn onClick={() => go("agents", "mcp")}>See servers</Btn></div>
          <div className="row"><span className="grow">Hooks</span><span>{d ? num(d.hooks.length) : "…"}</span><Btn onClick={() => go("agents", "hooks")}>See hooks</Btn></div>
          <div className="row"><span className="grow">Daily budget</span><span>{row.daily_budget ? money(row.daily_budget) : "None"}</span><Btn onClick={() => go("agents", "budgets")}>Set budget</Btn></div>
        </Card>
        {mine.length > 0 && <Card>
          <CardHead title="Running" />
          {mine.map((p) => <div className="row" key={p.pid}><span className="grow"><b>{p.cwd ? <ProjectLink name={base(p.cwd)} /> : `pid ${p.pid}`}</b><small>{p.state === "working" ? "Working" : "Idle"} · {cpu(p.cpu)} CPU · {bytes(p.rss)} · {dur(p.elapsed_secs)}</small></span><Btn icon="stop" onClick={() => onStop(p, false)}>Stop</Btn></div>)}
        </Card>}
      </>}
    </Drawer>
  );
}

function Detect({ d, onSaved, onAgain }: { d: Detection[]; onSaved: () => void; onAgain: () => void }) {
  const [on, setOn] = useState<Record<string, boolean>>(() => Object.fromEntries(d.map((x) => [x.id, x.enabled])));
  const [saved, setSaved] = useState(false);
  const found = d.filter((x) => x.found), missing = d.filter((x) => !x.found);
  const save = async () => { await call("settings", "set_tools", { enabled: d.filter((x) => on[x.id]).map((x) => x.id) }, () => ({})); setSaved(true); onSaved(); };
  const again = async () => { await call("agents", "tools", { refresh: true }, () => ({})); onAgain(); };
  const item = (x: Detection) => (
    <label className="ag-pick" key={x.id}>
      <input type="checkbox" checked={!!on[x.id]} onChange={(e) => { setOn({ ...on, [x.id]: e.target.checked }); setSaved(false); }} />
      <ToolLogo id={x.id} name={x.name} size={28} />
      <span className="grow"><b>{x.found ? <Link to={href("agents", "tools", { agent: x.id })}>{x.name}</Link> : x.name}</b> {x.found ? <Tag tone="green">Detected</Tag> : <Tag>Not found</Tag>}
        <small>{x.blurb}</small>{x.found && x.evidence && <small className="faint">{x.evidence}{x.version ? ` · ${x.version}` : ""}</small>}
        <span className="ag-caps">{x.capabilities.map((c) => <Tag key={c}>{c}</Tag>)}</span>
        {x.note && <small className="dim">{x.note}</small>}</span>
    </label>);
  return (
    <>
      <p className="dim">We look for each agent's command, its app and its data folder. Turn off any you want left out of totals and lists.</p>
      <Card><CardHead title="Detected" right={`${found.length} of ${d.length}`} />{found.length ? found.map(item) : <p className="empty">Nothing detected yet. Install an agent, then look again.</p>}</Card>
      <Card><CardHead title="Not found" right={`${missing.length}`} />{missing.map(item)}</Card>
      <div className="acts"><Btn primary onClick={save}>Save choices</Btn><Btn icon="refresh" onClick={again}>Look again</Btn>{saved && <span className="dim" role="status">Saved.</span>}</div>
    </>
  );
}
