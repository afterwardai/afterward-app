import { useState } from "react";
import { call } from "../../api";
import { ago, bytes } from "../../format";
import { Btn, Card, CardHead, Confirm, Page, StatStrip, Table, Tag, useLoad } from "../../kit";
import { sampleStartup, sampleTasks } from "./samples";
import type { StartupItem, Task } from "./types";
import { Notice, Switch, useAction } from "./ui";

export function Optimize() {
  const items = useLoad(() => call<StartupItem[]>("disk", "startup", null, sampleStartup));
  const tasks = useLoad(() => call<Task[]>("disk", "maintenance", null, sampleTasks));
  const { busy, error, act } = useAction();
  const [pending, setPending] = useState<Task | null>(null);
  const [results, setResults] = useState<Record<string, string>>({});
  const [local, setLocal] = useState<Record<string, boolean>>({});
  const toggle = async (i: StartupItem, on: boolean) => {
    setLocal((l) => ({ ...l, [i.id]: on }));
    const r = await act("t" + i.id, "disk", "startup_set", { id: i.id, enabled: on }, () => ({ ok: true }));
    if (!r) setLocal((l) => ({ ...l, [i.id]: !on }));
  };
  const run = async (t: Task) => {
    setPending(null);
    const r = await act<{ ok: boolean; message: string }>("m" + t.id, "disk", "maintenance_run", { id: t.id, confirm: true }, () => ({ ok: true, message: "Done." }));
    if (r) { setResults((x) => ({ ...x, [t.id]: r.message })); tasks.reload(); }
  };
  return (
    <Page title="Optimize" subtitle="What starts with your Mac, and routine maintenance" state={items}>
      {(list) => {
        const on = (i: StartupItem) => local[i.id] ?? i.enabled;
        const enabled = list.filter(on).length, heavy = list.filter((i) => (i.memory ?? 0) > 200e6).length;
        return <>
          <StatStrip stats={[
            { label: "Starts with your computer", value: String(enabled), note: `${list.length} found` },
            { label: "Using over 200 MB now", value: String(heavy), note: heavy ? "Worth a look" : "None use much memory" },
            { label: "Memory held by them", value: bytes(list.reduce((a, i) => a + (i.memory ?? 0), 0)), note: "Right now" },
          ]} />
          {error && <Notice tone="warn">{error}</Notice>}
          <div className="split">
            <Card>
              <CardHead title="Startup items" right="Turn one off to stop it starting at login" />
              <Table rows={list} rowKey={(i) => i.id}
                empty="Nothing besides the system itself starts at login."
                cols={[
                  { id: "n", label: "Item", render: (i) => <div className="cell"><b className="trunc">{i.name}</b><small className="mono faint trunc" title={i.path}>{i.label}</small></div> },
                  { id: "k", label: "Kind", render: (i) => <span className="dim">{i.scope}</span> },
                  { id: "m", label: "Memory now", align: "right", sort: (a, b) => (a.memory ?? 0) - (b.memory ?? 0), render: (i) => <span className="dim">{i.memory ? bytes(i.memory) : "not running"}</span> },
                  { id: "s", label: "On", align: "right", render: (i) => i.can_toggle ? <Switch on={on(i)} label={`${i.name} starts at login`} disabled={busy === "t" + i.id} onChange={(v) => toggle(i, v)} /> : <span className="faint" title="Needs an administrator to change">Admin</span> },
                ]} />
            </Card>
            <Card>
              <CardHead title="Maintenance" />
              {tasks.data && <ul className="tasks">{tasks.data.map((t) => (
                <li key={t.id}>
                  <div className="grow"><b>{t.title}</b><small className="dim">{t.detail}</small>
                    <small className="faint">{results[t.id] ?? (t.last_run ? `Last run ${ago(t.last_run)}` : t.needs_password ? "Needs your password" : "Never run")}</small></div>
                  <Btn icon="play" disabled={busy !== null} onClick={() => setPending(t)}>{busy === "m" + t.id ? "Running…" : "Run"}</Btn>
                </li>))}</ul>}
              <p className="faint note">Tasks that change system files ask for your password. Each one shows what it runs first.</p>
            </Card>
          </div>
          <Confirm open={!!pending} title={`${pending?.title}?`} confirm="Run" onCancel={() => setPending(null)} onConfirm={() => pending && run(pending)}
            body={pending && <>{pending.detail}{pending.needs_password && " Your system asks for your password."} <br /><br />Runs: <code className="mono">{pending.command}</code></>} />
          <p className="faint note">Startup items on this system: {list.some((i) => i.scope.startsWith("Launch")) ? "launch agents and background services" : list.some((i) => i.scope.startsWith("Autostart")) ? "autostart entries" : "listed from your system's startup folders"}. <Tag>Read only</Tag> items need an administrator.</p>
        </>;
      }}
    </Page>
  );
}
