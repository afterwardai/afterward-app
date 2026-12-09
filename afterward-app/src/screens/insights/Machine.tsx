import { Ico, iconFor } from "../../icons";
import { Loading } from "../../brand";
import { useEffect, useRef, useState } from "react";
import { Btn, Card, Confirm, Page, Table, Tag, type Col, useLoad } from "../../kit";
import { call } from "../../api";
import { Spark } from "../../Spark";
import { Meter } from "./charts";
import { Foot, Panel, meta, type Go } from "./common";
import { dur, mem, num, pct0, plural, rate, uptime } from "./fmt";
import { energySample, machineSample } from "./samples";
import type { EnergyRow, Group, MachineData, QuitResult } from "./types";
import { AgentLink } from "../../links";

const HISTORY = 60;
const PRESSURE = ["Normal", "Warning", "Critical"];

function useHistory(d: MachineData | null) {
  const h = useRef<{ cpu: number[]; mem: number[]; down: number[]; up: number[] }>({ cpu: [], mem: [], down: [], up: [] });
  const [, tick] = useState(0);
  useEffect(() => {
    if (!d) return;
    const s = d.snapshot, push = (a: number[], v: number) => { a.push(v); if (a.length > HISTORY) a.shift(); };
    push(h.current.cpu, s.cpu_total); push(h.current.mem, s.mem_used / s.mem_total); push(h.current.down, s.net_down); push(h.current.up, s.net_up);
    tick((n) => n + 1);
  }, [d]);
  return h.current;
}

export default function Machine(_: { go: Go }) {
  const state = useLoad(() => call<MachineData>("insights", "machine", {}, machineSample), [], 2000);
  const hist = useHistory(state.data);
  const energy = useLoad(() => call<EnergyRow[] | null>("insights", "machine_energy", {}, energySample), []);
  const [quit, setQuit] = useState<Group | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const m = meta("machine");

  const doQuit = async () => {
    if (!quit) return;
    const g = quit; setQuit(null);
    try { const r = await call<QuitResult>("insights", "machine_quit", { name: g.name, confirm: true }, () => ({ name: g.name, processes: g.pids.length, quit: g.pids.length, dry_run: false })); setNote(`Asked ${r.data.quit} of ${plural(r.data.processes, "process", "processes")} in ${g.name} to quit.`); }
    catch (e) { setNote(String(e)); }
    state.reload();
  };

  return (
    <Page title={m.title} subtitle={m.subtitle} state={state}>
      {(d) => {
        const s = d.snapshot, mc = d.machine;
        const pressureTone = s.pressure >= 2 ? "red" : s.pressure === 1 ? "amber" : undefined;
        const cols: Col<Group>[] = [
          { id: "name", label: "App", render: (r) => <><b><AgentLink name={r.name} /></b>{r.agent && <> <Tag tone="blue">agent</Tag></>}<span className="in-sub">{plural(r.pids.length, "process", "processes")}</span></>, sort: (a, b) => a.name.localeCompare(b.name) },
          { id: "cpu", label: "CPU", align: "right", render: (r) => `${num(r.cpu)}%`, sort: (a, b) => a.cpu - b.cpu },
          { id: "rss", label: "Memory", align: "right", render: (r) => mem(r.rss), sort: (a, b) => a.rss - b.rss },
          { id: "quit", label: "", align: "right", render: (r) => <Btn icon="stop" onClick={() => setQuit(r)} title={`Ask ${r.name} to quit`}>Quit</Btn> },
        ];
        const eCols: Col<EnergyRow>[] = [
          { id: "name", label: "App", render: (r) => <><b><AgentLink name={r.name} /></b>{r.agent && <> <Tag tone="blue">agent</Tag></>}</> },
          { id: "power", label: "Energy impact", align: "right", render: (r) => <b>{r.power.toFixed(1)}</b>, sort: (a, b) => a.power - b.power },
          { id: "cpu", label: "CPU", align: "right", render: (r) => `${num(r.cpu)}%`, sort: (a, b) => a.cpu - b.cpu },
        ];
        const b = s.battery;
        return <>
          <Card><div className="in-health">
            <div><span className="faint">Health</span><div className="score">{d.health.score}</div></div>
            <div className="tips">
              <b>{d.health.reason}</b>
              <span className="dim">{mc.model}, {mc.chip}, {mc.cores} cores, {mem(mc.memory)}. {mc.os}, {uptime(mc.uptime)}.</span>
              {d.health.tips.map((t, i) => <span key={i} className="dim">{t.text}</span>)}
            </div>
          </div></Card>
          <div className="in-sections">
            <Panel title="CPU" note={pct0(s.cpu_total * 100)}>
              <Spark values={hist.cpu} color="var(--ink-spark)" />
              <div className="in-cores" role="img" aria-label="Load on each core">{s.cores.map((c, i) => <i key={i} title={`Core ${i + 1}: ${pct0(c * 100)}`}><b style={{ height: `${Math.max(2, c * 100)}%` }} /></i>)}</div>
              <div className="in-fact"><span>Load average</span><span>{s.load.map((l) => l.toFixed(1)).join("  ")}</span></div>
            </Panel>
            <Panel title="Memory" note={`${mem(s.mem_used)} of ${mem(s.mem_total)}`}>
              <Spark values={hist.mem} color="var(--ink-spark)" />
              <Meter value={s.mem_used / s.mem_total} label="Memory in use" />
              <div className="in-fact"><span>Pressure</span><span>{pressureTone ? <Tag tone={pressureTone}>{PRESSURE[s.pressure]}</Tag> : PRESSURE[s.pressure] ?? "Normal"}</span></div>
              <div className="in-fact"><span>Swap</span><span>{s.swap_total > 0 ? `${mem(s.swap_used)} of ${mem(s.swap_total)}` : "none"}</span></div>
            </Panel>
            <Panel title="Disk" note={`${mem(s.disk_total - s.disk_used)} free`}>
              <Meter value={s.disk_used / s.disk_total} label="Disk in use" />
              <div className="in-fact"><span>Used</span><span>{mem(s.disk_used)} of {mem(s.disk_total)}</span></div>
            </Panel>
            <Panel title="Power" note={b ? pct0(b.level * 100) : "No battery"}>
              {b ? <>
                <Meter value={b.level} label="Battery level" />
                <div className="in-fact"><span>State</span><span>{b.charging ? "Charging" : b.on_ac ? "On power" : "On battery"}</span></div>
                {b.minutes_remaining !== null && !b.on_ac && <div className="in-fact"><span>Time left</span><span>{dur(b.minutes_remaining * 60)}</span></div>}
                {b.health_percent !== null && <div className="in-fact"><span>Battery health</span><span>{pct0(b.health_percent)}{b.cycles !== null ? `, ${num(b.cycles)} cycles` : ""}</span></div>}
                {b.temperature_c !== null && <div className="in-fact"><span>Temperature</span><span>{b.temperature_c.toFixed(1)} °C</span></div>}
              </> : <p className="dim">This Mac runs on mains power only.</p>}
            </Panel>
            <Panel title="Network" note={`${rate(s.net_down)} down`}>
              <Spark values={hist.down} color="var(--ink-spark)" />
              <div className="in-fact"><span>Download</span><span>{rate(s.net_down)}</span></div>
              <div className="in-fact"><span>Upload</span><span>{rate(s.net_up)}</span></div>
            </Panel>
            <Panel title="What agents cost this Mac" note={plural(d.agents.running, "process", "processes")}>
              <div className="in-fact"><span>Memory</span><span>{mem(d.agents.rss)} ({pct0(d.agents.mem_share * 100)} of the total)</span></div>
              <div className="in-fact"><span>CPU</span><span>{num(d.agents.cpu)}%</span></div>
              {d.agents.by_agent.length === 0 ? <p className="dim">No agents running right now.</p> : d.agents.by_agent.slice(0, 5).map((g) => <div key={g.name} className="in-fact"><span><AgentLink name={g.name} /></span><span>{mem(g.rss)}, {num(g.cpu)}% CPU</span></div>)}
            </Panel>
          </div>
          {note && <p className="dim" role="status">{note}</p>}
          <Card><div className="ch"><b className="with-ico"><Ico name={iconFor("Top apps")} />Top apps</b><span className="faint">by memory, quitting asks politely first</span></div>
            <Table cols={cols} rows={[...d.groups].sort((a, b) => b.rss - a.rss).slice(0, 12)} rowKey={(r) => r.name} empty="Nothing to list." /></Card>
          {d.energy_supported && <Card><div className="ch"><b className="with-ico"><Ico name={iconFor("Energy impact")} />Energy impact</b><span className="faint"><button className="in-link" onClick={energy.reload}>Measure again</button></span></div>
            {energy.loading && !energy.data ? <div className="in-body"><Loading compact label="Measuring for a few seconds…" /></div>
              : <Table cols={eCols} rows={energy.data ?? []} rowKey={(r) => r.name} empty="No energy data available." />}</Card>}
          <Foot>Numbers refresh every 2 seconds while this page is open.</Foot>
          <Confirm open={!!quit} title={`Quit ${quit?.name ?? ""}?`} body={quit ? `Sends a quit request to ${plural(quit.pids.length, "process", "processes")}. Unsaved work in them may be lost. This cannot be undone from here.` : ""} confirm="Quit" onConfirm={doQuit} onCancel={() => setQuit(null)} />
        </>;
      }}
    </Page>
  );
}
