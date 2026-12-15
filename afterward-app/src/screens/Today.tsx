// Today: both halves of the job on one screen. What you can clear from this Mac, and what your agents are doing.
import { useEffect, useRef, useState } from "react";
import { call, read, remembered, todaySummary } from "../api";
import { Loading } from "../brand";
import { ago, bytes, percent, tokens } from "../format";
import { Ico, type IconName } from "../icons";
import { atLeast, Btn, Confirm, Seg, Tag, useCountUp, useLoad } from "../kit";
import { Spark } from "../Spark";
import { PlanTiles, samplePlans, type LimitStatus } from "../limits";
import type { Summary } from "../types";
import { ReviewDrawer } from "./disk/SmartScan";
import { sampleScan } from "./disk/samples";
import type { Item, Scan } from "./disk/types";
import { Check } from "./disk/ui";
import { costSample } from "./insights/samples";
import type { CostData } from "./insights/types";
import { tr } from "./traces/api";
import { money } from "./traces/fmt";
import { AgentLink, Go as Link, href, navigate, ProjectLink, SessionLink, sessionHref } from "../links";
import { sampleLive } from "./traces/sample";
import { WrappedButton } from "./wrapped/Wrapped";
import type { Live, LiveAgent } from "./traces/types";

type Go = (area: string, page?: string) => void;
const WORDS = ["Nothing", "One thing", "Two things", "Three things", "Four things", "Five things"];
type Range = "1" | "7" | "30" | "90";
const RANGES: { id: Range; label: string }[] = [{ id: "1", label: "24 hours" }, { id: "7", label: "7 days" }, { id: "30", label: "30 days" }, { id: "90", label: "90 days" }];
const savedRange = (): Range => RANGES.find((r) => r.id === localStorage.getItem("today.range"))?.id ?? "7";

export function Today({ go }: { go: Go }) {
  const [state, setState] = useState<{ data: Summary; sample: boolean } | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [range, setRange] = useState<Range>(savedRange);
  const [shown, setShown] = useState<Range>(range); // the range the numbers on screen belong to
  const [tick, setTick] = useState(0);              // bumped by Rescan and after a cleanup
  const [force, setForce] = useState(false);
  const [scanning, setScanning] = useState(true);
  const pick = (r: Range) => { localStorage.setItem("today.range", r); setRange(r) };
  useEffect(() => {
    let live = true, busy = false;
    const load = () => {
      if (busy) return;
      busy = true;
      const [work, key] = read(() => todaySummary(+range));
      const old = key ? remembered<{ data: Summary; sample: boolean }>(key) : undefined;
      if (old) { setState((now) => now ?? old); }
      work.then((r) => { if (live) { setState(r); setShown(range); setErr(null) } }).catch((e) => live && setErr(String(e))).finally(() => { busy = false });
    };
    load(); const t = setInterval(load, 30_000);
    return () => { live = false; clearInterval(t); };
  }, [range, tick]);
  // The slow reads load on their own, so one of them never holds the whole page.
  const scan = useLoad(() => {
    setScanning(true);
    const read = call<Scan>("disk", "scan", { force }, sampleScan);
    return (force ? atLeast(900, read) : read).finally(() => setScanning(false));
  }, [tick]);
  const live = useLoad(() => tr<Live>("live", { record: false }, sampleLive), [tick], 5000);
  const cost = useLoad(() => call<CostData>("insights", "cost", { days: +range, agent: null }, () => costSample(+range, null)), [range, tick]);
  const limits = useLoad(() => call<LimitStatus>("limits", "status", undefined, () => ({ plans: samplePlans(), claude_connected: true })), [tick], 60_000);
  const rescan = () => { setForce(true); setTick((n) => n + 1); };

  if (err && !state) return <div className="soon"><h1>Today</h1><p>Could not read this Mac: {err}</p></div>;
  if (!state) return <div className="page"><Loading label="Reading your agent logs…" /></div>;
  const d = state.data;
  const label = RANGES.find((r) => r.id === shown)!.label;
  return (
    <div className="page">
      {state.sample && <div className="sample">Sample data. Run the app with <code>pnpm tauri dev</code> to read this Mac.</div>}
      <header className="phead td-head">
        <h1 className="lead">{headline(scan.data, live.data, d.attention.length)}</h1>
        <div className="acts">
          <Seg<Range> value={range} onChange={pick} options={RANGES} />
          <WrappedButton />
          <Btn icon="scan" busy={scanning} onClick={rescan} title="Measure the disk again and refresh agents">{scanning ? "Scanning…" : "Rescan"}</Btn>
        </div>
      </header>
      <Triage d={d} go={go} />
      {limits.data && (limits.data.plans.length > 0 || !limits.data.claude_connected) && (
        <section className="lim-band" aria-label="Plan limits">
          <div className="lim-band-head"><b className="with-ico"><Ico name="spend" size={15} />Plan limits</b><Btn onClick={() => go("agents", "budgets")}>{limits.data.claude_connected ? "Budgets" : "Connect Claude limits"}</Btn></div>
          {limits.data.plans.length > 0 && <PlanTiles plans={limits.data.plans} />}
        </section>
      )}
      <div className="two td-main">
        <Storage d={d} scan={scan.data} error={scan.error} scanning={scanning} updating={scan.loading} go={go} onCleaned={rescan} onStale={() => { setForce(false); scan.reload(); }} />
        <Agents live={live.data} error={live.error} go={go} reload={live.reload} />
      </div>
      <Strip d={d} label={label} spend={cost.data?.total ?? null} />
      <div aria-busy={range !== shown}><Sessions d={d} label={label} /></div>
    </div>
  );
}

const safeItems = (sc: Scan | null) => sc?.items.filter((i) => i.tier !== "only_here" && i.entries.length > 0) ?? [];
const safeSize = (sc: Scan | null) => safeItems(sc).reduce((a, i) => a + entrySize(i), 0);

/** One line that says both halves: space you can get back, and who is waiting. */
function headline(sc: Scan | null, lv: Live | null, attention: number) {
  const waiting = lv?.needs_input ?? 0;
  const parts = [
    safeSize(sc) > 0 ? `${bytes(safeSize(sc))} safe to clear` : null,
    waiting > 0 ? `${waiting} agent${waiting === 1 ? " needs" : "s need"} you` : null,
  ].filter(Boolean);
  if (parts.length) return parts.join(", ");
  if (attention > 0) return `${attention < WORDS.length ? WORDS[attention] : attention + " things"} ${attention === 1 ? "needs" : "need"} you`;
  return "All clear";
}

// ---- Storage: tick, review the dry run, move to the Trash ------------------------------------------------------------

const entrySize = (i: Item) => i.entries.reduce((a, e) => a + (i.id === "build_folders" ? e.artifact_bytes : e.bytes), 0);

function Storage({ d, scan, error, scanning, updating, go, onCleaned, onStale }: { d: Summary; scan: Scan | null; error: string | null; scanning: boolean; updating: boolean; go: Go; onCleaned: () => void; onStale: () => void }) {
  const [off, setOff] = useState<Set<string>>(new Set());
  const [review, setReview] = useState<{ entries: string[]; buildOnly: string[]; title: string } | null>(null);
  const s = d.system, used = s.disk_total - s.disk_free;
  const safe = safeItems(scan);
  const picked = safe.filter((i) => !off.has(i.id));
  const total = picked.reduce((a, i) => a + entrySize(i), 0);
  const look = scan?.items.filter((i) => i.tier === "only_here").reduce((a, i) => a + i.bytes, 0) ?? 0;
  const free = useCountUp(s.disk_free), clearable = useCountUp(total);
  const flip = (id: string) => setOff((o) => { const n = new Set(o); n.has(id) ? n.delete(id) : n.add(id); return n; });
  return (
    <section className={"card td-card" + (scanning ? " scanning" : "")} aria-label="Storage">
      <div className="ch"><b className="with-ico"><Ico name="disk" />Storage</b><span className="dim">{scanning ? "Scanning…" : scan ? `Scanned ${ago(scan.scanned_at)}` : ""}</span></div>
      <div className="td-disk">
        <span><b className="fig">{bytes(free)}</b> <span className="dim">free of {bytes(s.disk_total)}</span></span>
        <div className="td-meter" role="img" aria-label={`${percent(used, s.disk_total)}% of the disk is used`}><i style={{ width: `${percent(used, s.disk_total)}%` }} /></div>
      </div>
      {error ? <p className="empty">Could not scan: {error}</p>
        : !scan ? <Loading compact label="Looking for what can be cleared. The first scan can take a minute." />
        : safe.length === 0 ? <p className="empty">Nothing safe to clear right now.</p>
        : safe.map((i) => (
          <label className="row td-pick" key={i.id}>
            <Check on={!off.has(i.id)} label={`Clear ${i.title}`} onChange={() => flip(i.id)} />
            <span className="grow"><b><Link to={href("cleanup", "clean", { item: i.id })} title="See what is inside">{i.title}</Link></b><small>{i.regret}</small></span>
            <span className="mono">{bytes(entrySize(i))}</span>
          </label>))}
      <div className="td-foot">
        <Btn primary icon="trash" disabled={!picked.length || updating} onClick={() => setReview({ entries: picked.flatMap((i) => i.entries.map((e) => e.id)), buildOnly: [], title: "Review before clearing" })}>{picked.length ? `Review and clear ${bytes(clearable)}` : "Review and clear"}</Btn>
        <Btn icon="eye" onClick={() => go("cleanup", "clean")}>{look > 0 ? `${bytes(look)} needs a look` : "Open Smart scan"}</Btn>
      </div>
      <nav className="td-links" aria-label="More ways to free space">
        {([["files", "Large files"], ["models", "AI models"], ["containers", "Containers"], ["apps", "Apps"], ["automate", "Automations"]] as const).map(([p, l]) => <button key={p} onClick={() => go("cleanup", p)}><Ico name={p} size={14} />{l}</button>)}
      </nav>
      <ReviewDrawer req={review} onClose={() => setReview(null)} onDone={onCleaned} onStale={onStale} />
    </section>
  );
}

// ---- Agents running now ----------------------------------------------------------------------------------------------

const STATE: Record<string, { label: string; tone?: "amber" | "blue" }> = { working: { label: "Working", tone: "blue" }, needs_input: { label: "Needs you", tone: "amber" }, idle: { label: "Idle" }, unknown: { label: "Running" } };
const ORDER = ["needs_input", "working", "unknown", "idle"];

function Agents({ live, error, go, reload }: { live: Live | null; error: string | null; go: Go; reload: () => void }) {
  const [stopping, setStopping] = useState<LiveAgent | null>(null);
  const [fail, setFail] = useState<string | null>(null);
  const agents = [...(live?.agents ?? [])].sort((a, b) => ORDER.indexOf(a.state) - ORDER.indexOf(b.state));
  const m = live?.machine;
  const stop = async () => {
    const a = stopping!; setStopping(null);
    try { await call("agents", "stop", { pid: a.pid, force: false, confirm: true }, () => ({})); setFail(null); reload(); }
    catch (e) { setFail(String(e)); }
  };
  return (
    <section className="card td-card" aria-label="Agents now">
      <div className="ch"><b className="with-ico"><Ico name="agents" />Agents now</b><span className="dim">{live ? `${live.working} working, ${live.needs_input} ${live.needs_input === 1 ? "needs" : "need"} you` : ""}</span></div>
      {error ? <p className="empty">Could not read running agents: {error}</p>
        : !live ? <Loading compact label="Looking for running agents…" />
        : agents.length === 0 ? <p className="empty">No agents running. Start one in a terminal and it shows up here.</p>
        : agents.slice(0, 5).map((a) => (
          <div className="row td-agent" key={a.pid}>
            <span className="td-state"><Tag tone={(STATE[a.state] ?? STATE.unknown).tone}>{(STATE[a.state] ?? STATE.unknown).label}</Tag></span>
            <span className="grow">
              <b title={a.title ?? a.command}><SessionLink file={a.session_file ?? ""}>{a.title ?? a.command}</SessionLink></b>
              <small className="td-meta"><span><AgentLink name={a.kind} size={12} /> in {a.project ? <ProjectLink name={a.project} /> : "no folder"}</span><span className="td-nums">{bytes(a.rss)}{a.cost !== null ? `, ${money(a.cost)}` : ""}</span></small>
            </span>
            {/* Two fixed places, so Trace and Stop line up from one row to the next. */}
            <span className="td-acts">
              {a.session_file ? <Btn icon="trace" title="Open the trace" onClick={() => navigate(sessionHref(a.session_file!))}>{null}</Btn> : <span />}
              {a.state === "idle" ? <Btn icon="stop" title="Stop this idle agent" onClick={() => setStopping(a)}>{null}</Btn> : <span />}
            </span>
          </div>))}
      {agents.length > 5 && <p className="td-more"><button onClick={() => go("sessions", "live")}>Show {agents.length - 5} more in Live view</button></p>}
      {fail && <p className="empty bad">{fail}</p>}
      {m && m.memory_total > 0 && <div className="td-disk td-mem">
        <span className="td-memhead"><span className="dim">Memory</span><span className="dim">{bytes(m.memory_used)} of {bytes(m.memory_total)}</span>{m.swap_used > 4e9 && <b className="td-swap">Swapping {bytes(m.swap_used)}</b>}</span>
        <div className="td-meter" role="img" aria-label={`${percent(m.memory_used, m.memory_total)}% of memory in use`}><i className={m.memory_used / m.memory_total > 0.85 || m.swap_used > 4e9 ? "hot" : ""} style={{ width: `${percent(m.memory_used, m.memory_total)}%` }} /></div>
      </div>}
      <nav className="td-links" aria-label="More about agents">
        {([["sessions", "live", "activity", "Live view"], ["sessions", "logs", "warn", "Failures"], ["insights", "cost", "spend", "Cost"], ["insights", "findings", "savings", "Savings"]] as const).map(([area, page, icon, l]) => <button key={page} onClick={() => go(area, page)}><Ico name={icon} size={14} />{l}</button>)}
      </nav>
      <Confirm open={!!stopping} title={`Stop ${stopping?.kind ?? "agent"}?`} confirm="Stop" onCancel={() => setStopping(null)} onConfirm={stop}
        body={<>{stopping?.title ?? stopping?.project}. Unsaved agent work in this session will be lost.</>} />
    </section>
  );
}

function Triage({ d, go }: { d: Summary; go: Go }) {
  const [pick, setPick] = useState(0);
  const ref = useRef<HTMLDivElement>(null);
  const items = d.attention;
  const sel = Math.min(pick, Math.max(items.length - 1, 0));
  const onKey = (e: React.KeyboardEvent) => {
    const k = e.key.toLowerCase();
    if (/^[1-9]$/.test(k) && +k <= items.length) setPick(+k - 1);
    else if (k === "j") setPick(Math.min(sel + 1, items.length - 1));
    else if (k === "k") setPick(Math.max(sel - 1, 0));
  };
  if (items.length === 0) return null;
  if (items.length === 1) { const one = items[0]; return (
    <section className="card td-alert" aria-label="Needs you">
      <span className={"tag " + one.tone}>Needs a look</span>
      <span className="grow"><b>{one.title}</b> <span className="dim">{one.why}</span></span>
      <Btn onClick={() => go(one.goto)}>{one.action}</Btn>
    </section>
  ); }
  const it = items[sel];
  return (
    <section className="card triage" tabIndex={0} ref={ref} onKeyDown={onKey} aria-label="Needs you">
      <div className="tri-list">
        <div className="tri-h"><b>Needs you</b><span className="faint">1–{Math.min(items.length, 9)} · J K</span></div>
        {items.slice(0, 9).map((x, i) => (
          <button key={x.id} className={"tri-row" + (i === sel ? " on" : "")} onClick={() => setPick(i)}>
            <span className="key">{i + 1}</span><span><b>{x.title}</b><small>{x.subtitle}</small></span>
          </button>
        ))}
      </div>
      <div className="tri-detail">
        <span className={"tag " + it.tone}>Needs a look</span>
        <h2>{it.title}</h2><p className="dim">{it.subtitle}</p><p>{it.why}</p>
        <button className="btn primary" onClick={() => go(it.goto)}>{it.action}</button>
      </div>
    </section>
  );
}

function Strip({ d, label, spend }: { d: Summary; label: string; spend: number | null }) {
  const ink = "var(--ink-spark)";
  const cache = percent(d.cache_read, d.tokens_in + d.tokens_out + d.cache_read);
  const tiles = [
    { t: `Tokens, ${label}`, v: tokens(d.tokens_in + d.tokens_out + d.cache_read), n: d.cache_read > 0 ? `${cache}% from cache` : "all agents", series: d.tokens_series as number[] | undefined, icon: "activity" as IconName },
    { t: `Spend, ${label}`, v: spend === null ? "…" : money(spend), n: "estimated at list prices", series: undefined, icon: "spend" as IconName },
    { t: `Sessions, ${label}`, v: String(d.sessions), n: `${d.today_sessions} today`, series: undefined, icon: "sessions" as IconName },
  ];
  return (
    <section className="card strip td-strip" aria-label={`Last ${label}`}>
      {tiles.map((x) => (
        <div className="tile" key={x.t}>
          <span className="dim with-ico"><Ico name={x.icon} size={14} />{x.t}</span><b className="fig">{x.v}</b><small className="faint">{x.n}</small>
          {x.series ? <Spark values={x.series} color={ink} /> : <div className="spark-gap" />}
        </div>
      ))}
    </section>
  );
}

function Sessions({ d, label }: { d: Summary; label: string }) {
  const shown = d.recent, top = Math.max(...shown.map((s) => s.tokens_in + s.tokens_out), 1);
  return (
    <section className="card">
      <div className="ch"><b className="with-ico"><Ico name="history" />Latest sessions</b><span className="dim">{d.sessions} in {label}</span></div>
      {!d.has_logs && <p className="empty">No agent logs found yet. Start Claude Code and its sessions appear here.</p>}
      {d.has_logs && shown.length === 0 && <p className="empty">No sessions in the last {label}.</p>}
      {shown.map((s) => {
        const t = s.tokens_in + s.tokens_out;
        return (
          <div className="row td-open" key={s.id} onClick={() => navigate(sessionHref(s.file))}>
            <span className="dot" />
            <span className="grow"><b title={s.title}><SessionLink file={s.file}>{s.title || s.project || "Untitled session"}</SessionLink></b><small>{ago(s.last)} · <AgentLink name={s.agent} size={12} /> · <ProjectLink name={s.project} /></small></span>
            <span className="rt"><span className="mono">{tokens(t)}</span><i className="bar"><i style={{ width: `${Math.max(4, (t / top) * 100)}%` }} /></i></span>
          </div>
        );
      })}
    </section>
  );
}
