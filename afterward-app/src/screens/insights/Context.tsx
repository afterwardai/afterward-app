import { useState, type ReactNode } from "react";
import { Btn, Card, Empty, Page, useLoad } from "../../kit";
import { call } from "../../api";
import { ToolLogo } from "../../brand";
import { ProjectLink, SessionLink } from "../../links";
import { copy } from "../traces/fmt";
import { HBar, LineChart, SERIES } from "./charts";
import { Foot, Panel, meta, useDays, type Go } from "./common";
import { money, num, pct0, plural } from "./fmt";
import { contextSample } from "./samples";
import type { ContextData, Footprint, FootprintShare, Suggestion } from "./types";

const short = (n: number) => (n >= 1e6 ? `${(n / 1e6).toFixed(1)}M` : n >= 1e3 ? `${Math.round(n / 1e3)}K` : String(Math.round(n)));
const or = (n: number | null | undefined, show: (n: number) => string) => (n === null || n === undefined ? "–" : show(n));

/** Suggestions about what every request carries; the rest are about what makes a session grow. */
const AT_START = ["files", "skills", "mcp", "subagents", "start"];
/** Rules you can paste into an instruction file. Afterward only copies them. */
const RULES: Record<string, string> = {
  reading: "Search first, then read only the lines you need. Do not print whole files. Prefer code navigation over text search when it is available.",
  output: "Run tests and builds with quiet flags. Filter output before printing it. For large reads, use a subagent and report back.",
};
const PEAKS = ["under 25K", "25K to 50K", "50K to 100K", "100K to 150K", "150K to 200K", "over 200K"];
/** From this bucket on, a session is long enough to be worth splitting. */
const LONG_BUCKET = 4;

/** Every agent side by side, and the way to pick the one shown below. */
function Agents({ agents, shown, pick }: { agents: Footprint[]; shown: string; pick: (agent: string) => void }) {
  return (
    <div className="ctx-agents" role="group" aria-label="Agent">
      {agents.map((a) => (
        <button key={a.agent} type="button" aria-pressed={a.agent === shown} onClick={() => pick(a.agent)}>
          <span><b className="with-ico"><ToolLogo id={a.agent} name={a.name} size={14} />{a.name}</b><small className="faint">{a.main.runs === 0 ? plural(a.subagents.runs, "subagent run") : plural(a.main.runs, "session")}</small></span>
          <span className="v"><b>{a.main.runs === 0 ? "–" : short(a.main.first_median)}</b><small className="faint">before any work</small></span>
        </button>
      ))}
    </div>
  );
}

/** One sentence and one bar: what a session starts with against what it grows to. */
function Window({ d }: { d: Footprint }) {
  const start = d.main.first_median, peak = Math.max(d.peak_median, start), more = peak - start;
  const file = Math.max(0, ...d.files.map((f) => f.est_tokens));
  const hatched = file > 0 && file < start;
  const facts: [string, string][] = [
    [or(d.main.resent_pct, pct0), "of all context sent is the starting block again (estimate)"],
    [d.subagents.runs === 0 ? "–" : short(d.subagents.first_median), d.subagents.runs === 0 ? "no subagent runs" : "where a subagent starts"],
    [num(d.compactions), `${d.compactions === 1 ? "compaction" : "compactions"}, ${plural(d.past_400k, "session")} past 400K`],
    [or(d.cache?.hit_pct, pct0), d.cache ? `read from cache, saved about ${money(d.cache.saved)}` : "no cache data"],
  ];
  return (
    <Card className="ctx-hero">
      {d.main.runs === 0 ? <h2>Only subagent runs for {d.name} in this range.</h2> : <>
        <h2>A typical {d.name} session starts at <em>{short(start)} tokens</em> and peaks at {short(peak)}.</h2>
        <div className="ctx-labels">
          <div style={{ flexGrow: Math.max(start, peak * 0.24) }}><b>{short(start)}</b><span className="dim">first request</span></div>
          <div style={{ flexGrow: more }}><b>+{short(more)}</b><span className="dim">added while working</span></div>
        </div>
        <div className="ctx-window" role="img" aria-label={`Of ${short(peak)} tokens at a typical peak, ${short(start)} are in the first request`}>
          <i className="start" style={{ flexGrow: start }}>{hatched && <span style={{ width: `${(file / start) * 100}%` }} />}</i>
          <i className="more" style={{ flexGrow: more }} />
        </div>
        <div className="ctx-scale faint"><span>0</span><span>{short(peak)}, typical peak</span></div>
        <ul className="ctx-key dim">
          <li><i className="start" />Instructions, skills, tools and your first message</li>
          {hatched && <li><i className="file" />of which the longest instruction file, about {short(file)} (estimate)</li>}
          <li><i className="more" />Conversation and tool results</li>
        </ul>
      </>}
      <dl className="ctx-facts">{facts.map(([v, note]) => <div key={note}><dt>{v}</dt><dd className="faint">{note}</dd></div>)}</dl>
    </Card>
  );
}

function CopyRule({ text }: { text: string }) {
  const [done, setDone] = useState(false);
  return <Btn onClick={() => { void copy(text); setDone(true); }}>{done ? "Copied" : "Copy rule"}</Btn>;
}

/** What opening a suggestion shows beyond its sentence. */
function Detail({ s, d }: { s: Suggestion; d: Footprint }) {
  if (s.id === "files") return (
    <div className="tbl-wrap ctx-wide">
      <table className="tbl">
        <thead><tr><th>Instruction file</th><th className="right">Lines</th><th className="right">Tokens, estimate</th></tr></thead>
        <tbody>{d.files.map((f) => <tr key={f.path}><td className="mono">{f.path}{f.copies > 1 && <span className="faint"> in {f.copies} places</span>}</td><td className="right">{num(f.lines)}</td><td className="right">~{num(f.est_tokens)}</td></tr>)}</tbody>
      </table>
      {d.file_count > d.files.length && <p className="faint">{num(d.file_count - d.files.length)} smaller files not shown.</p>}
    </div>
  );
  if (s.id === "skills") return (
    <ul className="ctx-chips">{d.skills.unused.filter((x) => !x.used_elsewhere).map((x) => <li key={`${x.plugin ?? x.scope}:${x.name}`} title={x.plugin ? `Plugin ${x.plugin}` : `${x.scope} skill`}>{x.name}</li>)}</ul>
  );
  const rule = RULES[s.id];
  return rule ? <p className="ctx-rule mono">{rule}</p> : null;
}

function Cuts({ d, go }: { d: Footprint; go: Go }) {
  const groups = [
    { id: "start", title: "Before you type anything", note: "carried by every request", rows: d.suggestions.filter((s) => AT_START.includes(s.id)) },
    { id: "more", title: "While you work", note: "what makes a session grow", rows: d.suggestions.filter((s) => !AT_START.includes(s.id)) },
  ];
  return (
    <Panel title="Ways to cut it down" note={d.suggestions.length > 0 ? `${d.suggestions.length} found` : undefined} className="flush">
      {d.suggestions.length === 0 && <p className="dim ctx-none">Nothing stands out for {d.name} in this range.</p>}
      {groups.filter((g) => g.rows.length > 0).map((g) => (
        <section key={g.id}>
          <h3 className="ctx-group"><i className={g.id} />{g.title}<span className="faint">{g.note}</span></h3>
          {g.rows.map((s) => {
            const link = s.link, rule = RULES[s.id];
            return (
              <details key={`${d.agent}:${s.id}`} className="ctx-cut">
                <summary>
                  <span className="fig">{s.figure}<small className="faint">{s.caption}</small></span>
                  <b className="what">{s.title}</b>
                  {/* A button in a summary would also open or close the row. */}
                  <span className="act" onClick={(e) => e.preventDefault()}>
                    {link ? <Btn onClick={() => go(link.area, link.page)}>{link.label}</Btn> : rule ? <CopyRule text={rule} /> : null}
                  </span>
                  <span className="chev faint" aria-hidden="true">▸</span>
                </summary>
                <div className="ctx-more"><p className="dim">{s.body}</p><Detail s={s} d={d} /></div>
              </details>
            );
          })}
        </section>
      ))}
    </Panel>
  );
}

function Shares({ rows, empty, readers }: { rows: FootprintShare[]; empty: string; readers?: boolean }) {
  if (rows.length === 0) return <p className="dim">{empty}</p>;
  const top = Math.max(...rows.map((r) => r.share));
  return <>{rows.map((r) => <HBar key={r.name} label={r.name} value={pct0(r.share * 100)} fraction={r.share / top} color={readers && !r.reading ? "var(--ctx-soft)" : undefined} title={`${num(r.chars)} characters`} />)}</>;
}

function Sessions({ d }: { d: Footprint }) {
  const top = Math.max(1, ...d.peaks);
  return (
    <div className="in-grid2 wide even">
      <Panel title="Biggest sessions" note="context size over the session">
        {d.curves.length === 0 ? <p className="dim">No long sessions in this range.</p> : <>
          <LineChart label="Context size over time for the biggest sessions" lines={d.curves.map((c, i) => ({ id: c.file, values: c.values, color: SERIES[i % SERIES.length]! }))} yLabel={["Start of session to end. A sharp drop is a compaction.", short(Math.max(...d.curves.flatMap((c) => c.values)))]} />
          <ul className="in-legend">{d.curves.map((c, i) => <li key={c.file}><i style={{ background: SERIES[i % SERIES.length] }} />{d.agent === "claude" ? <SessionLink file={c.file}>{c.title}</SessionLink> : c.title} <span className="faint"><ProjectLink name={c.project} /> · peak {short(c.peak)}</span></li>)}</ul>
        </>}
      </Panel>
      <Panel title="How full sessions get" note="peak per session">
        <div className="in-hist" role="img" aria-label={`Sessions by peak context size: ${d.peaks.map((n, i) => `${PEAKS[i]}, ${n}`).join("; ")}`}>
          {d.peaks.map((n, i) => (
            <div key={PEAKS[i]} className={`in-hcol ${i >= LONG_BUCKET ? "ctx-long" : ""}`} title={`${PEAKS[i]}: ${n}`}>
              <span className="in-hn faint">{n}</span><i style={{ height: `${Math.max(n > 0 ? 3 : 0, (n / top) * 100)}%` }} /><span className="in-hl faint">{PEAKS[i]}</span>
            </div>
          ))}
        </div>
      </Panel>
    </div>
  );
}

function Habits({ d }: { d: Footprint }) {
  const cell = (n: number | null, title: string, why: string): ReactNode => (
    <div><b>{or(n, num)}</b><strong>{title}</strong><span className="faint">{n === null ? "Its logs do not show this" : why}</span></div>
  );
  return (
    <Panel title="Habits that cost you" note={d.name} className="flush">
      <div className="ctx-habits">
        {cell(d.habits.idle_replies, "Replies after 5 minutes", "The cache has usually expired")}
        {cell(d.habits.model_switches, "Model switches", "A new model starts with an empty cache")}
        {cell(d.compactions, "Compactions", "Old turns had to be summarized")}
      </div>
    </Panel>
  );
}

function Report({ d, go }: { d: ContextData["footprint"]; go: Go }) {
  const [picked, setPicked] = useState<string>();
  const shown = d.agents.find((a) => a.agent === picked) ?? d.agents[0]!;
  return (
    <>
      {d.agents.length > 1 && <Agents agents={d.agents} shown={shown.agent} pick={setPicked} />}
      <Window d={shown} />
      <Cuts d={shown} go={go} />
      <div className="in-grid2">
        <Panel title="Tool results" note={`${short(shown.tool_chars)} characters`}><Shares rows={shown.tools} empty="No tool results in this range." /></Panel>
        <Panel title="Shell output" note={`${short(shown.bash_chars)} characters`}>
          <Shares rows={shown.bash} empty="No shell output in this range." readers />
          {shown.bash.length > 0 && <ul className="in-legend"><li><i style={{ background: "var(--primary)" }} />reading and searching</li><li><i style={{ background: "var(--ctx-soft)" }} />everything else</li></ul>}
        </Panel>
      </div>
      <Sessions d={shown} />
      <Habits d={shown} />
      <Foot>
        The sent-again share assumes the first request's content stays in every later one, and tokens in files are characters divided by four. The logs do not say how the first request splits between instructions, skills and tools. Growth is the typical peak minus the typical first request. A skill counts as called when it was loaded, read or typed as a command. Afterward only reads these files.
        {d.unmeasured.length > 0 && ` Not measured: ${d.unmeasured.join(", ")}. ${d.unmeasured.length === 1 ? "Its logs do" : "Their logs do"} not give both the size of each request and what each tool returned.`}
      </Foot>
    </>
  );
}

export default function Context({ go }: { go: Go }) {
  const [days, control] = useDays(7, [7, 14]);
  const state = useLoad(() => call<ContextData>("insights", "context", { days }, () => contextSample(days)), [days]);
  const m = meta("context");
  return (
    <Page title={m.title} subtitle={m.subtitle} state={state} actions={control}>
      {(d) => d.footprint.agents.length === 0
        ? <Empty title="No sessions in this range">Run an agent that keeps a log, such as Claude Code or Codex, and its context use shows up here.</Empty>
        : <Report d={d.footprint} go={go} />}
    </Page>
  );
}
