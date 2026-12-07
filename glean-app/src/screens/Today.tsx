import { Loading } from "../brand";
import { useEffect, useRef, useState } from "react";
import { todaySummary } from "../api";
import { ago, bytes, percent, tokens } from "../format";
import type { Summary } from "../types";
import type { Screen } from "../App";
import { Spark } from "../Spark";

const WORDS = ["Nothing", "One thing", "Two things", "Three things", "Four things", "Five things"];

export function Today({ go }: { go: (s: Screen) => void }) {
  const [state, setState] = useState<{ data: Summary; sample: boolean } | null>(null);
  const [err, setErr] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    const load = () => todaySummary().then((r) => live && setState(r)).catch((e) => live && setErr(String(e)));
    load(); const t = setInterval(load, 30_000);
    return () => { live = false; clearInterval(t); };
  }, []);
  if (err) return <div className="soon"><h1>Today</h1><p>Could not read this Mac: {err}</p></div>;
  if (!state) return <div className="page"><Loading label="Reading your agent logs…" /></div>;
  const d = state.data, n = d.attention.length;
  return (
    <div className="page">
      {state.sample && <div className="sample">Sample data. Run the app with <code>pnpm tauri dev</code> to read this Mac.</div>}
      <h1 className="lead">{n === 0 ? "All clear" : `${n < WORDS.length ? WORDS[n] : n + " things"} ${n === 1 ? "needs" : "need"} you`}</h1>
      <Triage d={d} go={go} />
      <Strip d={d} />
      <div className="two">
        <Sessions d={d} />
        <Scheduled d={d} />
      </div>
    </div>
  );
}

function Triage({ d, go }: { d: Summary; go: (s: Screen) => void }) {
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
  if (items.length === 0) return (
    <section className="card pad"><b>Nothing needs you right now</b><p className="dim">Disk and memory are fine, and no agent is waiting on you.</p></section>
  );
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
        <button className="btn primary" onClick={() => go(it.goto as Screen)}>{it.action}</button>
      </div>
    </section>
  );
}

function Strip({ d }: { d: Summary }) {
  const s = d.system, ink = "var(--ink-spark)";
  const cache = percent(d.cache_read, d.tokens_in + d.tokens_out + d.cache_read);
  const tiles = [
    { t: "Tokens, 7 days", v: tokens(d.tokens_in + d.tokens_out + d.cache_read), n: d.cache_read > 0 ? `${cache}% from cache` : "all agents", series: d.tokens_series },
    { t: "Sessions, 7 days", v: String(d.week_sessions), n: `${d.today.length} today`, series: undefined as number[] | undefined },
    { t: "Memory in use", v: bytes(s.memory_used), n: `of ${bytes(s.memory_total)} · ${percent(s.memory_used, s.memory_total)}%`, series: undefined },
    { t: "Free on this Mac", v: bytes(s.disk_free), n: `${percent(s.disk_free, s.disk_total)}% of the disk`, series: undefined },
  ];
  return (
    <section className="card strip" aria-label="Last 7 days">
      {tiles.map((x) => (
        <div className="tile" key={x.t}>
          <span className="dim">{x.t}</span><b className="fig">{x.v}</b><small className="faint">{x.n}</small>
          {x.series ? <Spark values={x.series} color={ink} /> : <div className="spark-gap" />}
        </div>
      ))}
    </section>
  );
}

function Sessions({ d }: { d: Summary }) {
  const shown = d.today.slice(0, 6), top = Math.max(...shown.map((s) => s.tokens_in + s.tokens_out), 1);
  return (
    <section className="card">
      <div className="ch"><b>Today so far</b><span className="dim">{d.today.length} session{d.today.length === 1 ? "" : "s"}</span></div>
      {!d.has_logs && <p className="empty">No agent logs found yet. Start Claude Code and its sessions appear here.</p>}
      {d.has_logs && shown.length === 0 && <p className="empty">No sessions yet today.</p>}
      {shown.map((s) => {
        const t = s.tokens_in + s.tokens_out;
        return (
          <div className="row" key={s.id}>
            <span className="dot" />
            <span className="grow"><b title={s.title}>{s.title || s.project || "Untitled session"}</b><small>{ago(s.last)} · {s.project}</small></span>
            <span className="rt"><span className="mono">{tokens(t)}</span><i className="bar"><i style={{ width: `${Math.max(4, (t / top) * 100)}%` }} /></i></span>
          </div>
        );
      })}
    </section>
  );
}

function Scheduled({ d }: { d: Summary }) {
  const on = d.rules.filter((r) => r.enabled);
  return (
    <section className="card">
      <div className="ch"><b>Scheduled soon</b>{on.length > 0 && <span className="dim">{on.length} on</span>}</div>
      {on.length === 0 && <p className="empty">Nothing is scheduled. Turn a rule on and it runs by itself.</p>}
      {d.rules.map((r) => (
        <div className={"row" + (r.enabled ? "" : " off")} key={r.id}>
          <span className="glyph" />
          <span className="grow"><b>{r.name}</b><small>{r.detail}</small></span>
          <span className="mono dim">{r.enabled ? (r.next ?? "Soon") : "Off"}</span>
        </div>
      ))}
    </section>
  );
}
