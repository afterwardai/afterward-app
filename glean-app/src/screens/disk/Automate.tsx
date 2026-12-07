import { useEffect, useState } from "react";
import { call } from "../../api";
import { ago, bytes } from "../../format";
import { atLeast, Moving, Btn, Card, CardHead, Confirm, Empty, Page, Seg, Table, Tag, useLoad } from "../../kit";
import { sampleRulePreview, sampleRules, sampleRuns, sampleVault } from "./samples";
import type { Rule, RuleRun, Rules, VaultItem } from "./types";
import { Notice, Pick, Switch, TierTag, useAction } from "./ui";
import { ProjectLink } from "../../links";

type Mode = "rules" | "history" | "snapshots";
const OPTIONS: Record<string, { days?: number[]; gb?: number[] }> = {
  build: { gb: [20, 40, 60, 100, 200], days: [3, 7, 14, 30] },
  merged: { days: [0, 1, 3, 7, 14], gb: [1, 2, 5, 10, 20] },
  docker: { gb: [5, 10, 20, 50] },
  transcripts: { days: [30, 60, 90, 180] },
};

export function Automate() {
  const [mode, setMode] = useState<Mode>("rules");
  const rules = useLoad(() => call<Rules>("disk", "rules", null, sampleRules));
  const runs = useLoad(() => call<RuleRun[]>("disk", "rule_history", null, sampleRuns));
  return (
    <Page title="Automations" subtitle="Rules that run by themselves, and what they did" state={rules}
      actions={<Seg value={mode} onChange={setMode} options={[{ id: "rules", label: "Rules" }, { id: "history", label: "History" }, { id: "snapshots", label: "Saved snapshots" }]} />}>
      {(d) => mode === "rules" ? <RulesView d={d} reload={() => { rules.reload(); runs.reload(); }} runs={runs.data ?? []} />
        : mode === "history" ? <RunHistory runs={runs.data ?? []} /> : <Snapshots />}
    </Page>
  );
}

function RulesView({ d, reload, runs }: { d: Rules; reload: () => void; runs: RuleRun[] }) {
  const [sel, setSel] = useState(d.rules[0]?.id ?? "build");
  const [local, setLocal] = useState<Record<string, Partial<Rule>>>({});
  const { busy, error, act } = useAction();
  const [ask, setAsk] = useState<"run" | "unattended" | null>(null);
  const [running, setRunning] = useState(false);
  const [msg, setMsg] = useState<string | null>(null);
  const rules = d.rules.map((r) => ({ ...r, ...(local[r.id] ?? {}) }));
  const rule = rules.find((r) => r.id === sel) ?? rules[0];
  const set = async (id: string, patch: { enabled?: boolean; days?: number; gb?: number }) => {
    setLocal((l) => ({ ...l, [id]: { ...l[id], ...patch } }));
    const r = await act<Rule>("set" + id, "disk", "rule_set", { id, ...patch }, () => ({ ...rule, ...patch }) as Rule);
    if (r) { setLocal((l) => ({ ...l, [id]: {} })); reload(); }
  };
  const setUnattended = async (v: boolean) => { setAsk(null); const r = await act("unatt", "disk", "settings_set", { allow_unattended: v }, () => ({})); if (r) reload(); };
  // What each rule would clear right now: a dry run per rule.
  const previews = useLoad(async () => {
    const out: Record<string, RuleRun> = {};
    let sample = false;
    for (const r of d.rules) { const x = await call<RuleRun>("disk", "rule_preview", { id: r.id }, () => sampleRulePreview(r.id)); out[r.id] = x.data; sample = x.sample; }
    return { data: out, sample };
  }, [d.rules.map((r) => `${r.id}${r.days}${r.gb}`).join()]);
  const prev = (id: string) => previews.data?.[id];
  const run = async () => {
    setAsk(null); setRunning(true);
    const r = await atLeast(1100, act<RuleRun>("run", "disk", "rule_run", { id: rule.id, confirm: true }, () => ({ ...sampleRulePreview(rule.id), mode: "manual" as const, notes: ["Moved to the Trash."] })));
    setRunning(false);
    if (r) { setMsg(`${rule.name}: ${r.notes.join(" ")}`); reload(); previews.reload(); }
  };
  const last = runs.find((r) => r.rule === rule.id);
  const o = OPTIONS[rule.id] ?? {};
  return (
    <div className="split">
      <div className="stackcol">
        {d.rules.length === 0 && <Empty title="No rules">Rules appear here.</Empty>}
        {rules.map((r) => (
          <Card key={r.id} className={`rulecard ${r.id === rule.id ? "sel" : ""}`}>
            <div className="rule" onClick={() => setSel(r.id)}>
              <button className="rule-main" aria-pressed={r.id === rule.id} onClick={() => setSel(r.id)}>
                <span className="grow"><b>{r.title}</b><small className="dim">{r.detail}{r.last_run ? ` · last ran ${ago(r.last_run)}` : ""}</small></span>
                <span className="rt"><b className="num">{prev(r.id) ? bytes(prev(r.id)!.bytes) : "…"}</b><small className="faint">would clear now</small></span>
              </button>
              <Switch on={r.enabled} label={`${r.name} is on`} onChange={(v) => set(r.id, { enabled: v })} />
            </div>
          </Card>))}
      </div>
      <aside className="stackcol">
        {rule && <Card pad>
          <div className="row-flex"><b className="grow">Edit rule</b>{rule.archived_not_deleted ? <Tag>Archived, not deleted</Tag> : <TierTag tier={rule.tier} />}</div>
          <p className="sentence">
            {rule.id === "build" && <>When free space is below <Pick label="Free space below" value={rule.gb} options={o.gb!} fmt={(v) => `${v} GB`} onChange={(v) => set(rule.id, { gb: v })} /> clear build folders nobody opened for <Pick label="Idle days" value={rule.days} options={o.days!} fmt={(v) => `${v} days`} onChange={(v) => set(rule.id, { days: v })} />.</>}
            {rule.id === "merged" && <>Remove a workspace <Pick label="Days after merge" value={rule.days} options={o.days!} fmt={(v) => (v === 0 ? "as soon as" : `${v} days after`)} onChange={(v) => set(rule.id, { days: v })} /> its pull request merges. Ask first above <Pick label="Ask first above" value={rule.gb} options={o.gb!} fmt={(v) => `${v} GB`} onChange={(v) => set(rule.id, { gb: v })} />.</>}
            {rule.id === "docker" && <>Prune the Docker build cache above <Pick label="Cache size" value={rule.gb} options={o.gb!} fmt={(v) => `${v} GB`} onChange={(v) => set(rule.id, { gb: v })} />.</>}
            {rule.id === "transcripts" && <>Archive session transcripts older than <Pick label="Age" value={rule.days} options={o.days!} fmt={(v) => `${v} days`} onChange={(v) => set(rule.id, { days: v })} />.</>}
          </p>
          <div className="now"><span className="faint small">Right now</span>
            <p>{prev(rule.id) ? (prev(rule.id)!.bytes > 0 ? `It would clear ${bytes(prev(rule.id)!.bytes)}.` : "It would clear nothing: nothing matches yet.") : "Checking…"}</p>
            {prev(rule.id)?.notes.map((n) => <small key={n} className="dim">{n}</small>)}</div>
          <Btn primary icon="play" disabled={busy !== null || running || !prev(rule.id)?.bytes} onClick={() => setAsk("run")}>Run now</Btn>
          {running && <div className="scrim center"><div className="modal card pad"><Moving title={`Running: ${rule.name}`} note="What it clears goes to the Trash." /></div></div>}
          {last && <div className="lastrun"><span className="faint small">{last.mode === "dry_run" ? "Last check" : "Last run"}, {ago(last.time)}</span>{last.notes.map((n) => <small key={n}>{n}</small>)}</div>}
          {msg && <Notice tone="ok">{msg}</Notice>}{error && <Notice tone="warn">{error}</Notice>}
        </Card>}
        <Card pad>
          <b>Guardrails for every rule</b>
          <ul className="checks">{["Never touches uncommitted changes or unpushed commits", "Skips any folder an agent has open", "Only clears Rebuildable and On a remote items", "Everything moves to the Trash, nothing is deleted for good", "Every run is logged under History"].map((t) => <li key={t}><span aria-hidden>✓</span> {t}</li>)}</ul>
          <div className="row-flex unatt"><div className="grow"><b>Let enabled rules clean without asking</b><small className="dim">{d.allow_unattended ? "On. Enabled rules clean by themselves when they are due." : "Off. Enabled rules only check and report what they would clear. Nothing moves until you press Run now."}</small></div>
            <Switch on={d.allow_unattended} label="Let enabled rules clean without asking" onChange={(v) => (v ? setAsk("unattended") : setUnattended(false))} /></div>
        </Card>
      </aside>
      <Confirm open={ask === "run"} title={`Run “${rule?.name}” now?`} confirm="Run now" onCancel={() => setAsk(null)} onConfirm={run}
        body={<>{prev(rule?.id)?.bytes ? bytes(prev(rule.id)!.bytes) : "Whatever matches"} {rule?.id === "docker" ? "of Docker build cache is pruned by Docker." : rule?.archived_not_deleted ? "of transcripts are packed into an archive you can unpack from History, then the originals move to the Trash." : "is moved to the Trash. You can put it back from there."}</>} />
      <Confirm open={ask === "unattended"} title="Let rules clean without asking?" confirm="Allow" onCancel={() => setAsk(null)} onConfirm={() => setUnattended(true)}
        body="Rules you have switched on will move matching items to the Trash by themselves, at most once per interval, only while an item is idle and on its safe list. You can turn this off any time. Every run is logged." />
    </div>
  );
}

function RunHistory({ runs }: { runs: RuleRun[] }) {
  return (
    <Card>
      <CardHead title="What rules did" right={runs.length ? `${runs.length} runs` : undefined} />
      <Table rows={runs} rowKey={(r) => r.time + r.rule} empty="Nothing yet. Rules log every check and every run here."
        cols={[
          { id: "t", label: "When", render: (r) => <span title={r.time}>{ago(r.time)}</span> },
          { id: "n", label: "Rule", render: (r) => <b>{r.name}</b> },
          { id: "m", label: "Kind", render: (r) => <Tag tone={r.mode === "dry_run" ? undefined : "green"}>{r.mode === "dry_run" ? "Check only" : r.mode === "auto" ? "By itself" : "By you"}</Tag> },
          { id: "b", label: "Amount", align: "right", render: (r) => <b>{bytes(r.bytes)}</b> },
          { id: "o", label: "Notes", render: (r) => <span className="dim">{r.notes.join(" ")}</span> },
        ]} />
    </Card>
  );
}

function Snapshots() {
  const v = useLoad(() => call<VaultItem[]>("disk", "vault", null, sampleVault));
  const { busy, error, act } = useAction();
  const [msg, setMsg] = useState<string | null>(null);
  const [del, setDel] = useState<VaultItem | null>(null);
  useEffect(() => setMsg(null), []);
  const restore = async (i: VaultItem) => { const x = await act("r" + i.id, "disk", "vault_restore", { id: i.id, confirm: true }, () => ({ ok: true })); if (x) { setMsg(`Restored to ${i.path}.`); v.reload(); } };
  const remove = async (i: VaultItem) => { setDel(null); const x = await act("d" + i.id, "disk", "vault_delete", { id: i.id, confirm: true }, () => ({ ok: true })); if (x) v.reload(); };
  return (
    <Card>
      <CardHead title="Saved snapshots" right="Kept 30 days by default" />
      <p className="dim pad-x">Before a workspace with unsaved work is removed, Afterward saves its unpushed commits, uncommitted changes and untracked files here. Restore recreates the folder.</p>
      {msg && <Notice tone="ok">{msg}</Notice>}{error && <Notice tone="warn">{error}</Notice>}
      <Table rows={v.data ?? []} rowKey={(i) => i.id} empty="Nothing saved. Snapshots appear here after you remove a workspace that had unsaved work."
        cols={[
          { id: "n", label: "Workspace", render: (i) => <div className="cell"><b><ProjectLink name={i.name} /></b><small className="mono faint trunc">{i.path}</small></div> },
          { id: "c", label: "Holds", render: (i) => <span className="chips">{i.has_bundle && <Tag tone="blue">Unpushed commits</Tag>}{i.has_patch && <Tag tone="amber">Uncommitted changes</Tag>}{i.has_untracked && <Tag>Untracked files</Tag>}</span> },
          { id: "b", label: "Size", align: "right", render: (i) => <span>{bytes(i.bytes)}<br /><small className="faint">{ago(i.date)}</small></span> },
          { id: "a", label: "", align: "right", render: (i) => <span className="chips"><Btn icon="undo" primary disabled={busy !== null} onClick={() => restore(i)}>{busy === "r" + i.id ? "Restoring…" : "Restore"}</Btn><Btn disabled={busy !== null} onClick={() => setDel(i)}>Delete</Btn></span> },
        ]} />
      <Confirm open={!!del} title="Delete this snapshot?" confirm="Move to the Trash" onCancel={() => setDel(null)} onConfirm={() => del && remove(del)} body={`The snapshot of ${del?.name} moves to the Trash. You will not be able to recreate that workspace from Afterward afterwards.`} />
    </Card>
  );
}
