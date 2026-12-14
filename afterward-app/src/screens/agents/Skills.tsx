import { useEffect, useMemo, useRef, useState } from "react";
import { Btn, Card, CardHead, Confirm, Drawer, HowToRemove, Page, Seg, StatStrip, Table, Tag, useLoad, type Col } from "../../kit";
import { call } from "../../api";
import { Ico } from "../../icons";
import { ago, bytes } from "../../format";
import { act, refreshActivity, useTask } from "../../activity";
import { loadSkills, num, tilde, type Issue, type Quarantined, type RemovePlan, type Skill, type SkillsPage, type Verdict } from "./data";
import { AgentLink, Go as Link, href, ProjectLink, useParam } from "../../links";

const TONE: Record<Verdict, "green" | "amber" | "red" | undefined> = { safe: "green", caution: "amber", danger: "red", unscanned: undefined };
const SHORT: Record<Verdict, string> = { safe: "Safe", caution: "Check", danger: "Risky", unscanned: "Not scanned" };
const SORT: Record<Verdict, number> = { danger: 0, caution: 1, unscanned: 2, safe: 3 };
const SEV_TONE: Record<string, "green" | "amber" | "red" | "blue" | undefined> = { LOW: "blue", MEDIUM: "amber", HIGH: "red", CRITICAL: "red" };

/** The folder a project skill belongs to. Two projects often carry a skill with the same name, so the row has to say which. */
const projectOf = (s: Skill) => s.locations.map((l) => l.match(/\/([^/]+)\/\.(?:claude|agents)\/skills\//)?.[1]).find(Boolean) ?? null;
const where = (s: Skill) => s.scope === "project" ? projectOf(s) ?? "A project" : s.scope === "plugin" ? `Plugin ${s.plugin ?? ""}` : "Yours";

export function Skills() {
  const state = useLoad(() => loadSkills(), []);
  return <Page title="Skills" subtitle="What your agents can load, checked for risky scripts" state={state}>{(d) => <Body d={d} reload={state.reload} />}</Page>;
}

function Body({ d, reload }: { d: SkillsPage; reload: () => void }) {
  const [filter, setFilter] = useState<"all" | "look" | "new">("all");
  const [tool, setTool] = useState("All tools");
  const [query, setQuery] = useState("");
  const [sel, setSel] = useState<Set<string>>(new Set());
  const [open, setOpen] = useParam("skill"); // folder path, or the name an agent logged
  // The scan is a background task: it carries on if you leave this page, and is still here when you come back.
  const task = useTask("agents.skill_scan");
  const [asked, setAsked] = useState(0); // how many skills this page just asked for, until the task reports
  const scanning = asked > 0 || task?.status === "running";
  const progress = scanning ? { done: task?.status === "running" ? task.done : 0, total: (task?.status === "running" && task.total) || asked, name: task?.status === "running" ? task.note : "" } : null;
  // Pick up results when a scan ends, including one started before this visit.
  const was = useRef(task?.status);
  useEffect(() => { if (was.current === "running" && task?.status !== "running") reload(); was.current = task?.status; }, [task?.status, reload]);
  const [notice, setNotice] = useState<string | null>(null);
  const [plan, setPlan] = useState<{ paths: string[]; plan: RemovePlan } | null>(null);
  const [mode, setMode] = useState<RemoveMode>("delete");
  const [withProject, setWithProject] = useState(false);
  const [showRemoved, setShowRemoved] = useState(false);
  const [install, setInstall] = useState<{ command: string; downloads: string; needs_uv: boolean } | null>(null);

  const tools = useMemo(() => ["All tools", ...Array.from(new Set(d.skills.flatMap((s) => s.tools))).sort()], [d.skills]);
  const rows = useMemo(() => d.skills.filter((s) =>
    (tool === "All tools" || s.tools.includes(tool)) &&
    (filter === "all" || (filter === "look" && (s.verdict === "caution" || s.verdict === "danger")) || (filter === "new" && s.verdict === "unscanned")) &&
    (!query || [s.name, s.description, where(s)].some((t) => t.toLowerCase().includes(query.toLowerCase()))))
    .sort((a, b) => SORT[a.verdict] - SORT[b.verdict] || a.name.toLowerCase().localeCompare(b.name.toLowerCase())), [d.skills, tool, filter, query]);
  const agentCount = tools.filter((t) => t !== "All tools" && t !== "Project").length;
  const unscanned = d.skills.filter((s) => s.verdict === "unscanned");
  const bySel = d.skills.filter((s) => sel.has(s.real_path));
  const open1 = d.skills.find((s) => s.real_path === open) ?? d.skills.find((s) => s.name === open || s.name === open?.split(":").pop()) ?? null;
  const count = (v: Verdict) => d.skills.filter((s) => s.verdict === v).length;
  const engine = d.scanner.installed ? "skillspector" : "quick";

  const scan = async (targets: Skill[]) => {
    if (!targets.length || scanning) return;
    setNotice(null); setAsked(targets.length); refreshActivity(700);
    try {
      const r = await call<{ results: { ok: boolean }[] }>("agents", "skill_scan", { paths: targets.map((t) => t.real_path), engine: "auto" }, () => ({ results: targets.map(() => ({ ok: true })) }));
      const done = r.data.results.length, failed = r.data.results.filter((x) => !x.ok).length;
      setNotice(`${done < targets.length ? "Stopped. " : ""}Scanned ${done - failed} of ${targets.length} with ${engine === "quick" ? "the built-in quick check" : "SkillSpector"}${failed ? `; ${failed} could not be read` : ""}.`);
    } catch (e) { setNotice(String(e)); }
    setAsked(0); refreshActivity(); reload();
  };
  const stopScan = () => { if (task?.status === "running") void act("cancel", task.id); };

  const askRemove = async (paths: string[]) => {
    const r = await call<RemovePlan>("agents", "skill_remove", { paths, confirm: false }, () => ({ dry_run: true, mode: "quarantine", would_remove: paths.map((p) => p.split("/").pop()!), would_trash_project: [], skipped: [], reversible: true, note: "Scanner findings are heuristics, so check the ones you are unsure about first." }));
    setPlan({ paths, plan: r.data }); setMode("delete"); setWithProject(false);
  };
  const doRemove = async () => {
    if (!plan) return;
    try {
      const r = await call<{ removed: string[]; trashed_project: string[]; failed: { name: string; error: string }[] }>("agents", "skill_remove", { paths: plan.paths, confirm: true, mode, include_project: withProject }, () => ({ removed: [], trashed_project: [], failed: [] }));
      const n = r.data.removed.length + r.data.trashed_project.length;
      setNotice(`${mode === "delete" ? "Deleted" : mode === "trash" ? "Moved" : "Quarantined"} ${num(n)} skill${n === 1 ? "" : "s"}.${r.data.failed.length ? ` ${r.data.failed.length} failed: ${r.data.failed[0].error}` : ""}`);
    } catch (e) { setNotice(String(e)); }
    setPlan(null); setSel(new Set()); setOpen(null); reload();
  };
  const askInstall = async () => { const r = await call<{ command: string; downloads: string; needs_uv: boolean }>("agents", "install_scanner", { confirm: false }, () => ({ command: d.scanner.install_command, downloads: "SkillSpector and its dependencies", needs_uv: false })); setInstall(r.data); };
  const doInstall = async () => {
    setInstall(null); setNotice("Installing SkillSpector. This can take a few minutes.");
    try { const r = await call<{ message: string }>("agents", "install_scanner", { confirm: true }, () => ({ message: "Sample mode." })); setNotice(r.data.message); } catch (e) { setNotice(String(e)); }
    reload();
  };

  const cols: Col<Skill>[] = [
    { id: "sel", label: "", width: "32px", render: (s) => <input type="checkbox" aria-label={`Select ${s.name}`} checked={sel.has(s.real_path)} onClick={(e) => e.stopPropagation()} onChange={(e) => { const n = new Set(sel); e.target.checked ? n.add(s.real_path) : n.delete(s.real_path); setSel(n); }} /> },
    { id: "name", label: "Skill", sort: (a, b) => a.name.localeCompare(b.name), render: (s) => <div className="ag-name"><b><Link to={href("agents", "skills", { skill: s.real_path })}>{s.name}</Link></b><small>{s.description || "No description"}</small></div> },
    { id: "from", label: "From", sort: (a, b) => where(a).localeCompare(where(b)), render: (s) => {
      const agents = s.tools.filter((t) => t !== "Project");
      return <div className="ag-from">
        <span className="with-ico" title={`${where(s)}\n${tilde(s.locations[0] ?? s.real_path)}`}>{s.scope === "project" && <Ico name="folder" size={14} />}<span className="ag-where">{s.scope === "project" && projectOf(s) ? <ProjectLink name={projectOf(s)!} /> : where(s)}</span></span>
        {agents.length > 0 && <small className="dim ag-agents" title={agents.join(", ")}>{agents.slice(0, 2).map((t) => <AgentLink key={t} name={t} size={12} />)}{agents.length > 2 ? `+${agents.length - 2}` : ""}</small>}
      </div>;
    } },
    { id: "size", label: "Size", align: "right", sort: (a, b) => a.bytes - b.bytes, render: (s) => <span title={`${s.files} files${s.has_scripts ? ", has scripts" : ""}`}>{bytes(s.bytes)}</span> },
    { id: "v", label: "Verdict", sort: (a, b) => SORT[a.verdict] - SORT[b.verdict], render: (s) => <Tag tone={TONE[s.verdict]}>{SHORT[s.verdict]}</Tag> },
    { id: "score", label: "Score", align: "right", sort: (a, b) => (a.scan?.score ?? -1) - (b.scan?.score ?? -1), render: (s) => s.scan ? num(s.scan.score) : "–" },
  ];

  return (
    <>
      <StatStrip stats={[
        { label: "Skills", value: num(d.skills.length), note: `${agentCount} agent${agentCount === 1 ? " loads" : "s load"} them` },
        { label: "Do not install", value: num(count("danger")), note: "highest risk" },
        { label: "Worth a look", value: num(count("caution")), note: "review before keeping" },
        { label: "Not scanned", value: num(unscanned.length), note: unscanned.length ? "new or changed" : "all up to date" },
      ]} />
      {!d.scanner.installed && (
        <Card pad>
          <b>SkillSpector is not installed</b>
          <p className="dim">Until it is, skills are checked with a smaller built-in quick check that looks for risky commands, secrets access and hidden text. SkillSpector is NVIDIA's open-source scanner; it runs on this Mac and sends nothing from a skill to a language model. Afterward does not bundle it.</p>
          <div className="acts"><Btn icon="export" primary onClick={askInstall}>Install SkillSpector…</Btn><a className="dim" href={d.scanner.project_url} target="_blank" rel="noreferrer">About SkillSpector</a></div>
        </Card>)}
      <div className="ag-controls">
        <Seg value={filter} onChange={setFilter} options={[{ id: "all", label: "All" }, { id: "look", label: "Worth a look" }, { id: "new", label: "Not scanned" }]} />
        <select className="search ag-select" aria-label="Filter by agent" value={tool} onChange={(e) => setTool(e.target.value)}>{tools.map((t) => <option key={t} value={t}>{t === "Project" ? "Project skills" : t}</option>)}</select>
        <input className="search ag-find" type="search" placeholder="Search skills or projects" aria-label="Search skills or projects" value={query} onChange={(e) => setQuery(e.target.value)} />
        <div className="ag-do">
          {rows.length !== d.skills.length && <span className="dim">{num(rows.length)} shown</span>}
          {rows.some((s) => s.verdict === "danger") && <Btn onClick={() => setSel(new Set(rows.filter((s) => s.verdict === "danger").map((s) => s.real_path)))} title="Selects every skill rated Do not install, so you can read them and remove them together">Select high risk</Btn>}
          {d.quarantined.length > 0 && <Btn icon="archive" onClick={() => setShowRemoved(true)} title="Skills you took out of use. You can restore them.">Removed ({d.quarantined.length})</Btn>}
          {!progress && <Btn icon="scan" primary disabled={!d.skills.length} onClick={() => scan(unscanned.length ? unscanned : d.skills)} title="Scans skills that are new or changed. Unchanged ones keep their result.">{unscanned.length ? `Scan ${num(unscanned.length)} new` : "Rescan all"}</Btn>}
        </div>
      </div>
      {progress && <div className="ag-scan">
        <div className="sweep" aria-hidden="true" />
        <progress className="ag-prog" value={progress.done} max={Math.max(progress.total, 1)} aria-label="Scan progress" />
        <span className="dim grow" role="status">Scanning {Math.min(progress.done + 1, progress.total)} of {progress.total}{progress.name ? `: ${progress.name}` : ""}</span>
        <Btn icon="stop" onClick={stopScan} title="Stops the scan. Finished skills keep their result.">Stop</Btn>
      </div>}
      {notice && <div className="sample" role="status">{notice}</div>}
      <Card className="ag-skills">
        <Table cols={d.skills.some((s) => s.scan) ? cols : cols.filter((c) => c.id !== "score")} rows={rows} rowKey={(s) => s.real_path} onRow={(s) => setOpen(s.real_path)} selected={open1?.real_path ?? null}
          empty={d.skills.length ? "No skills match." : "No skills found. Skills live in folders like ~/.claude/skills and ~/.agents/skills."} />
      </Card>
      {sel.size > 0 && (
        <div className="ag-bar" role="region" aria-label="Selection">
          <b>{num(sel.size)} selected</b><Btn onClick={() => setSel(new Set())}>Clear</Btn><span className="grow dim">Deleted for good, unless you pick quarantine or the Trash next</span>
          <Btn icon="trash" danger onClick={() => askRemove(bySel.map((s) => s.real_path))}>Remove…</Btn>
        </div>)}
      <p className="dim ag-foot">Scans are static: nothing in a skill is run. SkillSpector's dependency check asks api.osv.dev about the package names and versions a skill lists. Findings are heuristics, so removal is reversible.</p>

      <Drawer open={!!open && !open1} onClose={() => setOpen(null)} title={open ?? ""}><p className="dim">No skill with this name is installed on this Mac now.</p></Drawer>
      <SkillDrawer s={open1} onClose={() => setOpen(null)} onScan={(s) => scan([s])} onRemove={(s) => askRemove([s.real_path])} busy={!!progress} />
      <Removed open={showRemoved} items={d.quarantined} onClose={() => setShowRemoved(false)} done={(m) => { setNotice(m); reload(); }} />
      <Confirm open={!!plan} title={plan && plan.plan.would_remove.length + plan.plan.would_trash_project.length === 0 ? "Nothing here can be removed" : `Remove ${plan ? plan.plan.would_remove.length : 0} skill${plan?.plan.would_remove.length === 1 ? "" : "s"}?`}
        confirm={mode === "delete" ? "Delete permanently" : mode === "trash" ? "Move to Trash" : "Move to quarantine"} wide onCancel={() => setPlan(null)} onConfirm={doRemove}
        body={plan && <PlanBody plan={plan.plan} mode={mode} setMode={setMode} withProject={withProject} setWithProject={setWithProject} />} />
      <Confirm open={!!install} title="Install NVIDIA SkillSpector?" confirm="Install" onCancel={() => setInstall(null)} onConfirm={doInstall}
        body={install && <>This runs <span className="mono">{install.command}</span>. It downloads {install.downloads} {install.needs_uv && <b>Needs uv: run <span className="mono">brew install uv</span> first.</b>}</>} />
    </>
  );
}

type RemoveMode = "delete" | "quarantine" | "trash";
function PlanBody({ plan, mode, setMode, withProject, setWithProject }: { plan: RemovePlan; mode: RemoveMode; setMode: (m: RemoveMode) => void; withProject: boolean; setWithProject: (b: boolean) => void }) {
  const list = (a: string[]) => a.slice(0, 6).join(", ") + (a.length > 6 ? ` and ${a.length - 6} more` : "");
  return (
    <div className="ag-plan">
      {plan.would_remove.length > 0 && <p>{list(plan.would_remove)}. {mode === "delete" ? "They are deleted for good, with the links other tools use. There is no undo."
        : mode === "quarantine" ? "They move to a quarantine with the links other tools use, and Removed lets you restore them."
        : "They move to the Trash with the links other tools use."}</p>}
      {plan.would_remove.length + plan.would_trash_project.length > 0 && <Seg value={mode} onChange={setMode} options={[{ id: "delete", label: "Delete permanently" }, { id: "quarantine", label: "Quarantine (can restore)" }, { id: "trash", label: "Move to Trash" }]} />}
      {plan.would_trash_project.length > 0 && <label className="ag-check"><input type="checkbox" checked={withProject} onChange={(e) => setWithProject(e.target.checked)} /> Also {mode === "delete" ? "delete" : "move"} {list(plan.would_trash_project)} (project skills){mode === "delete" ? " for good" : " to the Trash"}. Git shows the deletion.</label>}
      {plan.skipped.filter((s) => s.scope !== "project").slice(0, 4).map((s) => <p key={s.name} className="dim">{s.name}: {s.reason}.{s.uninstall_command && <> Run <span className="mono">{s.uninstall_command}</span>.</>}</p>)}
      <p className="dim">{plan.note}</p>
    </div>
  );
}

function SkillDrawer({ s, onClose, onScan, onRemove, busy }: { s: Skill | null; onClose: () => void; onScan: (s: Skill) => void; onRemove: (s: Skill) => void; busy: boolean }) {
  return (
    <Drawer open={!!s} onClose={onClose} title={s?.name ?? ""}>
      {s && <>
        <p className="dim">{s.description || "No description."}</p>
        <div className="acts"><Tag tone={TONE[s.verdict]}>{s.verdict_label}</Tag>{s.scan && <Tag>{s.scan.engine === "quick" ? "Quick check" : `SkillSpector ${s.scan.scanner_version}`}</Tag>}{s.scan && !s.scan.complete && <Tag tone="amber">Not fully inspected</Tag>}{s.has_scripts && <Tag>Has scripts</Tag>}</div>
        <dl className="kv">
          <dt>Used by</dt><dd className="ag-agents">{s.tools.map((t) => <AgentLink key={t} name={t} />)}</dd>
          <dt>Where</dt><dd>{s.scope === "plugin" ? `Plugin ${s.plugin ?? ""}${s.plugin_version ? ` ${s.plugin_version}` : ""}` : s.scope === "project" ? (projectOf(s) ? <>Project <ProjectLink name={projectOf(s)!} /></> : "A project in your folders") : "Your own skills"}</dd>
          <dt>Folder</dt><dd className="mono">{tilde(s.real_path)}</dd>
          {s.locations.filter((l) => l !== s.real_path).map((l) => <><dt key={l + "k"}>Linked from</dt><dd key={l} className="mono">{tilde(l)}</dd></>)}
          <dt>Size</dt><dd>{num(s.files)} files, {bytes(s.bytes)}</dd>
          {s.modified && <><dt>Changed</dt><dd>{ago(s.modified)}</dd></>}
          {s.scan && <><dt>Scanned</dt><dd>{ago(s.scan.scanned_at)}, risk score {num(s.scan.score)}</dd></>}
        </dl>
        <div className="acts"><Btn icon="scan" primary disabled={busy} onClick={() => onScan(s)}>{s.scan ? "Scan again" : "Scan this skill"}</Btn><Btn icon="trash" danger onClick={() => onRemove(s)}>Remove…</Btn>
          <Btn icon="folder" onClick={() => call("settings", "reveal", { path: s.real_path }, () => ({}))}>Show folder</Btn></div>
        {s.scan && <Card>
          <CardHead title="Findings" right={`${num(s.scan.issues.length)}`} />
          {s.scan.issues.length === 0 ? <p className="empty">Nothing risky found.</p> : s.scan.issues.map((i, k) => <IssueView key={k} i={i} />)}
        </Card>}
        {!s.scan && <p className="dim">Not scanned yet. Scanning reads the skill's files and never runs them.</p>}
      </>}
    </Drawer>
  );
}

function IssueView({ i }: { i: Issue }) {
  return (
    <div className="ag-issue">
      <div className="acts"><Tag tone={SEV_TONE[i.severity]}>{i.severity.toLowerCase()}</Tag><b>{i.finding || i.category}</b></div>
      <small className="faint mono">{i.rule} · {i.file}{i.line ? `:${i.line}` : ""} · {Math.round(i.confidence * 100)}% sure</small>
      {i.explanation && <p className="dim">{i.explanation}</p>}
      {i.remediation && <p>{i.remediation}</p>}
      {i.snippet && <pre className="ag-code">{i.snippet}</pre>}
    </div>
  );
}

function Removed({ open, items, onClose, done }: { open: boolean; items: Quarantined[]; onClose: () => void; done: (msg: string) => void }) {
  const [forget, setForget] = useState<Quarantined | null>(null);
  const [forGood, setForGood] = useState(true);
  const restore = async (q: Quarantined) => {
    try { await call("agents", "skill_restore", { id: q.id, confirm: true }, () => ({})); done(`Restored ${q.name} to ${tilde(q.original_path)}.`); }
    catch (e) { done(String(e)); }
  };
  const doForget = async () => { if (!forget) return; try { await call("agents", "skill_forget", { id: forget.id, permanent: forGood, confirm: true }, () => ({})); done(forGood ? `Deleted ${forget.name}.` : `Moved ${forget.name} to the Trash.`); } catch (e) { done(String(e)); } setForget(null); };
  return (
    <>
      <Drawer open={open} onClose={onClose} title="Removed skills">
        {items.length === 0 ? <p className="dim">Nothing removed. Skills you remove wait here until you restore or delete them.</p> : items.map((q) => (
          <Card key={q.id}><div className="row">
            <span className="grow"><b>{q.name}</b><small>{ago(q.removed_at)} · {bytes(q.bytes)} · <span className="ag-agents">{q.tools.map((t) => <AgentLink key={t} name={t} size={12} />)}</span></small>
              <small className="faint mono">{tilde(q.original_path)}</small>{q.top_finding && <small className="dim">{q.top_finding}</small>}</span>
            {q.verdict && <Tag tone={TONE[q.verdict as Verdict]}>{SHORT[q.verdict as Verdict] ?? q.verdict}</Tag>}
            <Btn icon="undo" onClick={() => restore(q)}>Restore</Btn><Btn icon="trash" onClick={() => { setForGood(true); setForget(q); }}>Delete</Btn>
          </div></Card>))}
      </Drawer>
      <Confirm open={!!forget} title={`Delete ${forget?.name}?`} confirm={forGood ? "Delete permanently" : "Move to Trash"} body="The saved copy leaves the quarantine." aside={<HowToRemove permanent={forGood} onChange={setForGood} />} onCancel={() => setForget(null)} onConfirm={doForget} />
    </>
  );
}
