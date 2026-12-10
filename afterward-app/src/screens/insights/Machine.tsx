import { Ico, iconFor } from "../../icons";
import { Loading } from "../../brand";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Bar, Btn, Card, Confirm, Page, Table, Tag, type Col, useLoad } from "../../kit";
import { call } from "../../api";
import { Foot, meta, type Go } from "./common";
import { dur, mem, num, pct0, plural, rate, uptime } from "./fmt";
import { energySample, machineSample } from "./samples";
import type { EnergyRow, Group, MachineData, QuitResult } from "./types";
import { AgentLink } from "../../links";

const HISTORY = 60, EVERY = 2;
const PRESSURE = ["Normal", "Warning", "Critical"];
type Tone = "amber" | "red";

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

/** Amber and red only when a number is in a range worth a look. */
const tone = (v: number, warn: number, bad: number): Tone | undefined => (v >= bad ? "red" : v >= warn ? "amber" : undefined);

/** The last two minutes as a line with a soft fill. `top` fixes the scale so a steady 80% reads as 80%, not as a flat line. */
function Trend({ values, top, state, under, scale, label }: { values: number[]; top: number; state?: Tone; under?: number[]; scale: string; label: string }) {
  const W = 240, H = 72, n = values.length;
  if (n < 2) return <div className="mc-trend"><div className="mc-plot mc-wait" /><div className="mc-axis"><span>Reading…</span></div></div>;
  const y = (v: number) => H - 3 - (H - 8) * Math.min(Math.max(v / top, 0), 1);
  // The line always spans the card: now is the right edge, and it slides once a full window of readings is held.
  const x = (i: number) => ((i / (n - 1)) * W).toFixed(1);
  const line = values.map((v, i) => `${i ? "L" : "M"}${x(i)},${y(v).toFixed(1)}`).join(" ");
  const second = under && under.length > 1 ? under.map((v, i) => `${i ? "L" : "M"}${x(i)},${y(v).toFixed(1)}`).join(" ") : null;
  const last = values[n - 1], ago = n * EVERY;
  return (
    <div className={`mc-trend ${state ?? ""}`}>
      <div className="mc-plot" role="img" aria-label={label}>
        <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden="true">
          <line className="g" x1="0" x2={W} y1={y(top)} y2={y(top)} /><line className="g" x1="0" x2={W} y1={y(top / 2)} y2={y(top / 2)} />
          <path className="a" d={`${line} L${W},${H} L0,${H}Z`} />
          {second && <path className="u" d={second} />}
          <path className="l" d={line} />
        </svg>
        <i className="mc-dot" style={{ left: "100%", top: `${((y(last) / H) * 100).toFixed(2)}%` }} />
        <span className="mc-ymax">{scale}</span>
      </div>
      <div className="mc-axis"><span>{ago < 90 ? `${ago} s ago` : `${Math.round(ago / 60)} min ago`}</span><span>now</span></div>
    </div>
  );
}

/** A labelled level with a bar. Cobalt until the number is worth a look. */
function Level({ label, value, text, state }: { label: string; value: number; text: ReactNode; state?: Tone }) {
  return (
    <div className="mc-level">
      <div className="mc-lrow"><span>{label}</span><b>{text}</b></div>
      <div role="meter" aria-label={label} aria-valuenow={Math.round(value * 100)} aria-valuemin={0} aria-valuemax={100}><Bar value={value} tone={state} /></div>
    </div>
  );
}

const Facts = ({ rows }: { rows: [string, ReactNode][] }) =>
  <dl className="mc-facts">{rows.map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>;

function Vital({ title, status, fig, sub, children, facts, className = "" }: { title: ReactNode; status?: ReactNode; fig: ReactNode; sub?: ReactNode; children?: ReactNode; facts?: [string, ReactNode][]; className?: string }) {
  return (
    <Card className={`mc-vital ${className}`}>
      <div className="mc-vh"><b className="with-ico"><Ico name={iconFor(title)} />{title}</b>{status}</div>
      <div className="mc-fig"><span className="fig">{fig}</span>{sub && <span className="faint">{sub}</span>}</div>
      {children}
      {facts && facts.length > 0 && <Facts rows={facts} />}
    </Card>
  );
}

/** The score as a ring that fills once when the page opens. */
function Ring({ score, state }: { score: number; state: "green" | "amber" | "red" }) {
  return (
    <div className={`mc-ring ${state}`} role="img" aria-label={`Health ${score} out of 100`}>
      <svg viewBox="0 0 100 100" aria-hidden="true"><circle className="t" cx="50" cy="50" r="44" /><circle className="v" cx="50" cy="50" r="44" pathLength="1" strokeDasharray={`${Math.min(Math.max(score, 0), 100) / 100} 1`} /></svg>
      <b>{score}</b><small>of 100</small>
    </div>
  );
}

export default function Machine({ go }: { go: Go }) {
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
    <Page title={m.title} subtitle={m.subtitle} state={state} actions={<span className="mc-live" role="status"><i aria-hidden="true" />Live, every {EVERY} seconds</span>}>
      {(d) => {
        const s = d.snapshot, mc = d.machine, b = s.battery, score = d.health.score;
        const level = score >= 80 ? "green" : score >= 55 ? "amber" : "red";
        const verdict = level === "green" ? "Healthy" : level === "amber" ? "Needs attention" : "Strained";
        const memTone: Tone | undefined = s.pressure >= 2 ? "red" : s.pressure === 1 ? "amber" : undefined;
        const swapRatio = s.swap_total > 0 ? s.swap_used / s.swap_total : 0;
        const free = s.disk_total - s.disk_used, diskUsed = s.disk_used / s.disk_total;
        const cpuTone = tone(s.cpu_total, 0.7, 0.9);
        // Never offered for an agent: stopping one is done from the Agents page.
        const hog = [...d.groups].filter((g) => !g.agent).sort((a, c) => c.rss - a.rss)[0];
        const squeezed = s.pressure >= 1 || swapRatio >= 0.8;
        const topApps = [...d.groups].sort((a, c) => c.rss - a.rss).slice(0, 12);
        const maxRss = Math.max(...topApps.map((g) => g.rss), 1);
        const agentTop = Math.max(...d.agents.by_agent.map((g) => g.rss), 1);
        const netTop = Math.max(...hist.down, ...hist.up, 1e5);

        const cols: Col<Group>[] = [
          { id: "name", label: "App", render: (r) => <><b><AgentLink name={r.name} /></b>{r.agent && <> <Tag tone="blue">agent</Tag></>}<span className="in-sub">{plural(r.pids.length, "process", "processes")}</span></>, sort: (a, c) => a.name.localeCompare(c.name) },
          { id: "cpu", label: "CPU", align: "right", render: (r) => `${num(r.cpu)}%`, sort: (a, c) => a.cpu - c.cpu },
          { id: "rss", label: "Memory", align: "right", render: (r) => <span className="mc-memcell"><Bar value={r.rss / maxRss} />{mem(r.rss)}</span>, sort: (a, c) => a.rss - c.rss },
          { id: "quit", label: "", align: "right", render: (r) => <Btn icon="stop" onClick={() => setQuit(r)} title={`Ask ${r.name} to quit`}>Quit</Btn> },
        ];
        const eTop = Math.max(...(energy.data ?? []).map((r) => r.power), 1);
        const eCols: Col<EnergyRow>[] = [
          { id: "name", label: "App", render: (r) => <><b><AgentLink name={r.name} /></b>{r.agent && <> <Tag tone="blue">agent</Tag></>}</> },
          { id: "power", label: "Energy impact", align: "right", render: (r) => <span className="mc-memcell"><Bar value={r.power / eTop} /><b>{r.power.toFixed(1)}</b></span>, sort: (a, c) => a.power - c.power },
          { id: "cpu", label: "CPU", align: "right", render: (r) => `${num(r.cpu)}%`, sort: (a, c) => a.cpu - c.cpu },
        ];

        return <>
          <Card className="mc-hero">
            <Ring score={score} state={level} />
            <div className="mc-who">
              <div className="mc-title"><b>{d.health.reason}</b><Tag tone={level === "green" ? "green" : level === "amber" ? "amber" : "red"}>{verdict}</Tag></div>
              <ul className="mc-chips" aria-label="This Mac">{[mc.chip, `${mc.cores} cores`, mem(mc.memory), mc.os, uptime(mc.uptime)].map((c) => <li key={c} className="tag">{c}</li>)}</ul>
            </div>
            {(d.health.tips.length > 0 || (squeezed && hog)) && <div className="mc-tips">
              {d.health.tips.map((t, i) => <p key={i}><span>{t.text}</span>{t.action && t.goto && <button className="in-link" onClick={() => go(t.goto![0], t.goto![1])}>{t.action}</button>}</p>)}
              {squeezed && hog && <div><Btn icon="stop" onClick={() => setQuit(hog)} title={`Ask ${hog.name} to quit`}>Quit {hog.name}</Btn><small className="faint"> {mem(hog.rss)} across {plural(hog.pids.length, "process", "processes")}</small></div>}
            </div>}
          </Card>

          <div className="mc-grid">
            <Vital title="CPU" fig={pct0(s.cpu_total * 100)} sub={`of ${plural(s.cores.length, "core")}`} status={cpuTone ? <Tag tone={cpuTone}>Busy</Tag> : undefined}
              facts={[["Load average", s.load.map((l) => l.toFixed(1)).join("  ")]]}>
              <Trend values={hist.cpu} top={1} state={cpuTone} scale="100%" label="CPU use over the last two minutes" />
              <div className="mc-cores" role="img" aria-label="Load on each core">{s.cores.map((c, i) => <i key={i} className={c >= 0.85 ? "hot" : ""} title={`Core ${i + 1}: ${pct0(c * 100)}`}><b style={{ height: `${Math.max(3, c * 100)}%` }} /></i>)}</div>
            </Vital>

            <Vital title="Memory" fig={mem(s.mem_used)} sub={`of ${mem(s.mem_total)}`} status={<Tag tone={memTone}>{PRESSURE[s.pressure] ?? "Normal"}</Tag>}
              facts={[["Available", mem(s.mem_available)], ["Pressure", PRESSURE[s.pressure] ?? "Normal"]]}>
              <Trend values={hist.mem} top={1} state={memTone} scale="100%" label="Memory in use over the last two minutes" />
              <Level label="In use" value={s.mem_used / s.mem_total} text={pct0((s.mem_used / s.mem_total) * 100)} state={memTone} />
              {s.swap_total > 0 ? <Level label="Swap" value={swapRatio} text={`${mem(s.swap_used)} of ${mem(s.swap_total)}`} state={tone(swapRatio, 0.6, 0.9)} /> : <Level label="Swap" value={0} text="None" />}
            </Vital>

            <Card className="mc-vital mc-agents">
              <div className="mc-vh"><b className="with-ico"><Ico name={iconFor("Agents")} />Agents</b><span className="faint">{plural(d.agents.running, "process", "processes")}</span></div>
              <div className="mc-fig"><span className="fig">{mem(d.agents.rss)}</span><span className="faint">{pct0(d.agents.mem_share * 100)} of the memory, {num(d.agents.cpu)}% CPU</span></div>
              <div className="mc-share" role="img" aria-label={`Agents hold ${pct0(d.agents.mem_share * 100)} of the memory`}><i style={{ width: `${Math.max(d.agents.mem_share > 0 ? 1.5 : 0, d.agents.mem_share * 100)}%` }} /></div>
              {d.agents.by_agent.length === 0 ? <p className="dim">No agents running right now.</p>
                : <div className="mc-by">{d.agents.by_agent.slice(0, 5).map((g) => (
                  <div key={g.name} className="mc-agent"><span><AgentLink name={g.name} /></span><Bar value={g.rss / agentTop} /><span className="mc-num">{mem(g.rss)}<small className="faint"> {num(g.cpu)}%</small></span></div>))}</div>}
            </Card>

            <Vital title="Disk" fig={mem(free)} sub={`free of ${mem(s.disk_total)}`} status={tone(diskUsed, 0.85, 0.92) ? <Tag tone={tone(diskUsed, 0.85, 0.92)}>Low space</Tag> : undefined}
              facts={[["Used", mem(s.disk_used)], ["Capacity", mem(s.disk_total)]]}>
              <Level label="Used" value={diskUsed} text={pct0(diskUsed * 100)} state={tone(diskUsed, 0.85, 0.92)} />
              <button className="in-link mc-go" onClick={() => go("cleanup")}>Find what to clean</button>
            </Vital>

            {b ? <Vital title="Power" fig={pct0(b.level * 100)} sub={b.charging ? "Charging" : b.on_ac ? "On power" : b.minutes_remaining !== null ? `On battery, ${dur(b.minutes_remaining * 60)} left` : "On battery"}
              status={b.charging ? <Tag tone="green">Charging</Tag> : undefined}
              facts={[...(b.health_percent !== null ? [["Battery health", `${pct0(b.health_percent)}${b.cycles !== null ? `, ${num(b.cycles)} cycles` : ""}`] as [string, string]] : []), ...(b.temperature_c !== null ? [["Temperature", `${b.temperature_c.toFixed(1)} °C`] as [string, string]] : [])]}>
              <Level label="Battery" value={b.level} text={pct0(b.level * 100)} state={b.charging || b.on_ac ? undefined : b.level < 0.15 ? "red" : b.level < 0.3 ? "amber" : undefined} />
            </Vital>
              : <Vital title="Power" fig="Mains" sub="No battery"><p className="dim">This Mac runs on mains power only.</p></Vital>}

            <Vital title="Network" fig={rate(s.net_down)} sub="down" facts={[["Download", rate(s.net_down)], ["Upload", rate(s.net_up)]]}>
              <Trend values={hist.down} under={hist.up} top={netTop} scale={rate(netTop)} label="Download and upload over the last two minutes" />
            </Vital>
          </div>

          {note && <p className="dim" role="status">{note}</p>}
          <Card><div className="ch"><b className="with-ico"><Ico name={iconFor("Top apps")} />Top apps</b><span className="faint">by memory, quitting asks politely first</span></div>
            <Table cols={cols} rows={topApps} rowKey={(r) => r.name} empty="Nothing to list." /></Card>
          {d.energy_supported && <Card><div className="ch"><b className="with-ico"><Ico name={iconFor("Energy impact")} />Energy impact</b><span className="faint"><button className="in-link" onClick={energy.reload}>Measure again</button></span></div>
            {energy.loading && !energy.data ? <div className="in-body"><Loading compact label="Measuring for a few seconds…" /></div>
              : <Table cols={eCols} rows={energy.data ?? []} rowKey={(r) => r.name} empty="No energy data available." />}</Card>}
          <Foot>Numbers refresh every {EVERY} seconds while this page is open.</Foot>
          <Confirm open={!!quit} title={`Quit ${quit?.name ?? ""}?`} body={quit ? `Sends a quit request to ${plural(quit.pids.length, "process", "processes")}. Unsaved work in them may be lost. This cannot be undone from here.` : ""} confirm="Quit" onConfirm={doQuit} onCancel={() => setQuit(null)} />
        </>;
      }}
    </Page>
  );
}
