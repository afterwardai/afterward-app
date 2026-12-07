// One session in full: the Langfuse-style trace. Highlights, span tree with timeline, messages, files, cost.
import { useMemo, useState, type KeyboardEvent } from "react";
import { Btn, Card, CardHead, Confirm, Seg, Table, Tag, useLoad } from "../../kit";
import { Spark } from "../../Spark";
import { bytes, tokens } from "../../format";
import { clock, copy, dateTime, duration, int, money, msDuration, pct, shortPath } from "./fmt";
import { tr } from "./api";
import { sampleDetail } from "./sample";
import { Code, JsonTree, KV, Meter, Sel } from "./parts";
import { CompareModal, ShareModal } from "./Dialogs";
import type { Detail, DetailBody, Note, SessionRow, Span, Turn } from "./types";

type Tab = "highlights" | "tree" | "messages" | "files" | "cost";
type RowRef = { k: "s" } | { k: "t"; t: number } | { k: "p"; t: number; i: number };
const rid = (r: RowRef) => (r.k === "s" ? "s" : r.k === "t" ? `t${r.t}` : `t${r.t}s${r.i}`);

interface Props { row: SessionRow; others: SessionRow[]; onNote: (id: string, n: Note) => void; onTrashed: () => void; toast: (t: string) => void }

export function TraceView({ row, others, onNote, onTrashed, toast }: Props) {
  const file = row.id;
  const state = useLoad(() => tr<Detail>("detail", { file }, () => sampleDetail(file)), [file]);
  const [tab, setTab] = useState<Tab>("highlights");
  const [sel, setSel] = useState<string>("s");
  const [pane, setPane] = useState<"input" | "output" | "details">("input");
  const [dialog, setDialog] = useState<null | "share" | "compare" | "trash">(null);
  const d = state.data;
  const act = (method: string, ok: string) => tr<{ path?: string }>(method, { file }, () => ({ path: "~/Downloads/sample" })).then((r) => toast(r.data.path ? `${ok} ${shortPath(r.data.path)}` : ok)).catch((e) => toast(String(e)));

  return (
    <div className="tr-detail">
      <div className="tr-dhead">
        <h2>{row.title}</h2>
        <div className="tr-badges">
          <Tag tone={row.outcome.tone === "blue" ? "blue" : undefined}>{row.outcome.label}</Tag><Tag>{row.agent}</Tag><Tag>{row.project}</Tag>
          {row.branch && <Tag>{row.branch}</Tag>}{!row.folder_exists && <Tag tone="amber">Folder deleted</Tag>}
        </div>
        <div className="tr-actions">
          <Btn primary disabled={!row.resumable} title={row.resumable ? "Opens Terminal in this folder and resumes the session" : "The folder is gone, or this agent cannot be resumed from here"} onClick={() => tr("resume", { file }, () => ({})).then(() => toast("Opening Terminal")).catch((e) => toast(String(e)))}>Resume</Btn>
          <Btn onClick={() => setDialog("compare")}>Compare</Btn>
          <Btn onClick={() => setDialog("share")} disabled={row.agent !== "Claude"} title={row.agent === "Claude" ? "Save a redacted copy of the conversation" : "Sharing is built for Claude Code sessions"}>Share</Btn>
          <Btn onClick={() => act("export_markdown", "Saved")} disabled={row.agent !== "Claude"}>Export Markdown</Btn>
          <Btn onClick={() => act("reveal", "Revealed")}>Reveal log</Btn>
          <Btn onClick={() => { copy(row.session_id); toast("Session ID copied") }}>Copy ID</Btn>
          <Btn danger onClick={() => setDialog("trash")}>Move log to Trash…</Btn>
        </div>
        <Annotate file={file} note={d?.note ?? row.note} d={d} row={row} onNote={onNote} />
      </div>
      {state.error ? <Card pad>{state.error}</Card> : !d ? <p className="dim">Reading the session's log…</p> : !d.readable ? (
        <Card pad><b>Steps are available for Claude Code sessions</b><p className="dim">Everything in the list comes from {row.agent}'s own history: {int(row.tokens)} tokens, {money(row.cost)} at list prices. Its steps and messages are not recorded in a form that can be read in full.</p></Card>
      ) : (
        <>
          <div className="tr-tabs"><Seg<Tab> value={tab} onChange={setTab} options={[{ id: "highlights", label: "Highlights" }, { id: "tree", label: "Span tree" }, { id: "messages", label: "Messages" }, { id: "files", label: "Files" }, { id: "cost", label: "Cost" }]} /></div>
          {tab === "highlights" && <Highlights d={d} onPick={(id) => { setSel(id); setPane("output"); setTab("tree") }} />}
          {tab === "tree" && <Tree d={d} sel={sel} setSel={setSel} pane={pane} setPane={setPane} />}
          {tab === "messages" && <Messages b={d.detail} />}
          {tab === "files" && <Files b={d.detail} />}
          {tab === "cost" && <CostTab d={d} />}
        </>
      )}
      {dialog === "share" && <ShareModal file={file} onClose={() => setDialog(null)} />}
      {dialog === "compare" && <CompareModal row={row} others={others} onClose={() => setDialog(null)} />}
      <Confirm open={dialog === "trash"} title="Move this session log to the Trash?" confirm="Move to Trash" onCancel={() => setDialog(null)}
        body={<>{row.title}. The log is {bytes(row.bytes)}. You can put it back from the Trash. Nothing else is touched.</>}
        onConfirm={() => { setDialog(null); tr("trash_log", { file, confirm: true }, () => ({})).then(() => { toast("Moved to the Trash"); onTrashed() }).catch((e) => toast(String(e))) }} />
    </div>
  );
}

// MARK: your own marks

function Annotate({ file, note, d, row, onNote }: { file: string; note: Note; d: Detail | null; row: SessionRow; onNote: (id: string, n: Note) => void }) {
  const [open, setOpen] = useState(false);
  const [tag, setTag] = useState("");
  const [text, setText] = useState<string | null>(null);
  const set = (patch: Partial<Note>) => tr<Note>("note_set", { id: file, ...patch }, () => ({ ...note, ...patch })).then((r) => onNote(file, r.data));
  const t = row.trace, cost = d?.cost ?? row.cost, usual = d?.usual_cost ?? 0;
  const facts: [string, boolean][] = [];
  if (t) {
    if (t.loops > 0) facts.push([`Looped ${t.loops}×`, true]);
    if (t.tool_calls >= 10 && t.tool_errors / t.tool_calls > 0.2) facts.push(["Many failures", true]);
    if (t.peak_context > 150_000) facts.push(["Long context", true]);
    if (t.compactions > 0) facts.push([`Compacted ${t.compactions}×`, false]);
    if (t.tool_errors > 0) facts.push([`${t.tool_errors} failed`, true]);
  }
  if (usual > 0 && cost > usual * 1.5) facts.push([`${(cost / usual).toFixed(1)}× your usual cost`, cost > usual * 2]);
  return (
    <div className="tr-annot">
      <div className="tr-badges">{facts.map(([f, warn]) => <Tag key={f} tone={warn ? "amber" : undefined}>{f}</Tag>)}{note.tags.map((x) => <Tag key={x} tone="blue">{x}</Tag>)}</div>
      <div className="tr-marks" role="group" aria-label="Your marks">
        <button className={"tr-icon" + (note.verdict === 1 ? " on" : "")} aria-pressed={note.verdict === 1} title="Good run" onClick={() => set({ verdict: note.verdict === 1 ? 0 : 1 })}>Good</button>
        <button className={"tr-icon" + (note.verdict === -1 ? " on bad" : "")} aria-pressed={note.verdict === -1} title="Bad run" onClick={() => set({ verdict: note.verdict === -1 ? 0 : -1 })}>Bad</button>
        <button className={"tr-icon" + (note.starred ? " on" : "")} aria-pressed={note.starred} title="Star to find it again" onClick={() => set({ starred: !note.starred })}>{note.starred ? "Starred" : "Star"}</button>
        <button className={"tr-icon" + (open || note.text || note.tags.length ? " on" : "")} aria-expanded={open} onClick={() => setOpen(!open)}>Tags and note</button>
      </div>
      {open && (
        <div className="tr-note">
          <div className="tr-tagrow">
            <input value={tag} onChange={(e) => setTag(e.target.value)} placeholder="Add a tag and press return" aria-label="Add a tag"
              onKeyDown={(e) => { if (e.key === "Enter" && tag.trim()) { set({ tags: [...note.tags, tag.trim()] }); setTag("") } }} />
            {note.tags.map((x) => <button key={x} className="tr-chip" title="Remove this tag" onClick={() => set({ tags: note.tags.filter((y) => y !== x) })}>{x} ×</button>)}
          </div>
          <textarea value={text ?? note.text} onChange={(e) => setText(e.target.value)} onBlur={() => { if (text !== null && text !== note.text) set({ text }); setText(null) }} rows={4} placeholder="A note on this run" aria-label="Your note on this run" />
          <small className="faint">Saved on this Mac only.</small>
        </div>
      )}
    </div>
  );
}

// MARK: highlights

function Highlights({ d, onPick }: { d: Detail; onPick: (id: string) => void }) {
  const b = d.detail, f = d.facts;
  const stuck = b.turns.flatMap((t) => t.spans.map((s, i) => ({ t, s, i }))).filter((x) => x.s.failed);
  const first = b.turns[0], last = [...b.turns].reverse().find((t) => t.reply);
  const hit = f.cache_hit_rate;
  return (
    <div className="tr-hl">
      <div className="tr-hl-main">
        <Card pad>
          <span className="faint">What you asked</span><p className="tr-ask">{first?.prompt.slice(0, 500)}</p>
          {last && <><span className="faint">The last thing the agent said</span><p>{last.reply.slice(0, 700)}</p></>}
        </Card>
        <Card>
          <CardHead title="Where it got stuck" right={stuck.length ? `${stuck.length} failed call${stuck.length === 1 ? "" : "s"}` : undefined} />
          {stuck.length === 0 && <p className="empty">No tool call failed.</p>}
          {stuck.slice(0, 8).map(({ t, s, i }) => (
            <button className="tr-stuck" key={s.id} onClick={() => onPick(rid({ k: "p", t: t.id, i }))}>
              <span className={"tr-dot " + (s.denied ? "amber" : "red")} />
              <span><b>{s.denied ? `You declined ${s.title}` : `${s.title} failed`}</b><small className="mono">{s.output.split("\n").filter(Boolean).pop() ?? s.input}</small></span>
              <span className="faint">Turn {t.id + 1}</span>
            </button>
          ))}
        </Card>
        <Card>
          <CardHead title="Files it changed" right={b.files.length ? `${b.files.length} files` : undefined} />
          {b.files.length === 0 && <p className="empty">No file was edited.</p>}
          {b.files.slice(0, 8).map((x) => <div className="row" key={x.path}><span className="grow mono" title={x.path}><span className="tr-head-trunc">{x.path}</span></span><span className="mono">+{x.added} −{x.removed}</span></div>)}
        </Card>
      </div>
      <div className="tr-hl-side">
        <Card pad>
          <b>How this session went</b>
          <KV k="Working time" v={duration(b.seconds)} /><KV k="Waiting on you" v={duration(f.wait_seconds)} />
          <KV k="Turns" v={int(b.turns.length)} /><KV k="Tool calls" v={b.failed ? `${int(b.tool_calls)}, ${b.failed} failed` : int(b.tool_calls)} warn={b.failed > 0} />
          <KV k="Cost" v={money(b.cost)} />
          <KV k="Peak context" v={`${tokens(f.peak_context)} tokens`} warn={f.peak_context > 150_000} />
          {f.compactions > 0 && <KV k="Compactions" v={f.compactions} />}
          {hit !== null && <KV k="Cache hit rate" v={pct(hit)} />}
          <b className="tr-sub">Against your usual</b>
          <KV k="Cost" v={d.usual_cost > 0 ? `${(b.cost / d.usual_cost).toFixed(1)}× a typical session` : "–"} warn={d.usual_cost > 0 && b.cost > d.usual_cost * 2} />
          {f.context.length > 1 && <><b className="tr-sub">Context size over the session</b><Spark values={f.context} color="var(--ink-spark)" /></>}
          {f.loops[0] && <p className="tr-loop"><b>{f.loops[0].what}</b><small className="mono">{f.loops[0].detail}</small></p>}
          <p className="faint tr-small">A written summary needs a language model. Afterward does not send your sessions to one, so this page shows only what the log records.</p>
        </Card>
      </div>
    </div>
  );
}

// MARK: span tree

type Filter = "all" | "errors" | "denied";

const kindOf = (name: string, failed: boolean): [string, string] => {
  const n = name.toLowerCase();
  if (failed) return ["!", "bad"];
  if (n.includes("bash") || n.includes("shell") || n.includes("exec")) return ["sh", "k1"];
  if (n.includes("edit") || n.includes("write") || n.includes("patch")) return ["ed", "k2"];
  if (n.includes("read") || n.includes("grep") || n.includes("glob") || n.includes("search")) return ["rd", "k3"];
  if (n.startsWith("mcp")) return ["mcp", "k4"];
  return ["fn", "k5"];
};

function Tree({ d, sel, setSel, pane, setPane }: { d: Detail; sel: string; setSel: (s: string) => void; pane: "input" | "output" | "details"; setPane: (p: "input" | "output" | "details") => void }) {
  const b = d.detail;
  const [filter, setFilter] = useState<Filter>("all");
  const [tool, setTool] = useState("");
  const [find, setFind] = useState("");
  const [minMs, setMinMs] = useState(0);
  const [minCost, setMinCost] = useState(0);
  const [folded, setFolded] = useState<Set<number>>(new Set());
  const tools = useMemo(() => [...new Set(b.turns.flatMap((t) => t.spans.map((s) => s.name)))].sort(), [b]);
  const filtering = filter !== "all" || !!tool || !!find || minMs > 0;
  const rows = useMemo(() => {
    const out: RowRef[] = [{ k: "s" }];
    const q = find.toLowerCase();
    for (const t of b.turns) {
      if (t.cost < minCost) continue;
      const idx = t.spans.map((s, i) => ({ s, i })).filter(({ s }) => (filter === "all" || (filter === "errors" && s.failed) || (filter === "denied" && s.denied)) && s.ms >= minMs && (!tool || s.name === tool)
        && (!q || s.title.toLowerCase().includes(q) || s.name.toLowerCase().includes(q))).map((x) => x.i);
      if (filtering && !idx.length) continue;
      out.push({ k: "t", t: t.id });
      if (folded.has(t.id) && !filtering) continue;
      for (const i of idx) out.push({ k: "p", t: t.id, i });
    }
    return out;
  }, [b, filter, tool, find, minMs, minCost, folded, filtering]);

  const move = (by: number) => { const i = Math.max(0, rows.findIndex((r) => rid(r) === sel)); const n = rows[Math.min(Math.max(i + by, 0), rows.length - 1)]; if (n) { setSel(rid(n)); setPane("input") } };
  const fold = (close: boolean) => {
    const r = rows.find((x) => rid(x) === sel); if (!r || r.k === "s") return;
    const t = r.t; if (close && r.k === "p") setSel(`t${t}`);
    setFolded((f) => { const n = new Set(f); if (close) n.add(t); else n.delete(t); return n });
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement) return;
    if (e.key === "ArrowDown") { e.preventDefault(); move(1) } else if (e.key === "ArrowUp") { e.preventDefault(); move(-1) }
    else if (e.key === "ArrowLeft") { e.preventDefault(); fold(true) } else if (e.key === "ArrowRight") { e.preventDefault(); fold(false) }
  };
  const failed = b.failed, outTok = b.turns.reduce((s, t) => s + t.out_tokens, 0);
  const total = Math.max(b.seconds, 1);
  const spanCount = rows.filter((r) => r.k === "p").length;

  return (
    <div className="tr-tree">
      <div className="tr-totals" aria-label="Totals for this trace">
        {[["Latency", duration(b.seconds), `${b.turns.length} turns`], ["Output tokens", tokens(outTok), ""], ["Cost", money(b.cost), ""], ["Tool calls", int(b.tool_calls), failed ? `${failed} failed` : "none failed"], ["Model calls", int(b.model_calls), ""]]
          .map(([k, v, n]) => <div key={k}><span className="faint">{k}</span><b className="fig">{v}</b>{n && <small className={failed && k === "Tool calls" ? "warn" : "faint"}>{n}</small>}</div>)}
      </div>
      <div className="tr-filters">
        <Seg<Filter> value={filter} onChange={setFilter} options={[{ id: "all", label: "All spans" }, { id: "errors", label: "Failed" }, { id: "denied", label: "Declined" }]} />
        <Sel label="Duration" value={minMs} onChange={setMinMs} options={[{ id: 0, label: "Any duration" }, { id: 1000, label: "Slower than 1 s" }, { id: 5000, label: "Slower than 5 s" }, { id: 30_000, label: "Slower than 30 s" }]} />
        <Sel label="Turn cost" value={minCost} onChange={setMinCost} options={[{ id: 0, label: "Any cost" }, { id: 1, label: "Turns over $1" }, { id: 5, label: "Turns over $5" }, { id: 10, label: "Turns over $10" }]} />
        <Sel label="Tool" value={tool} onChange={setTool} options={[{ id: "", label: "Tool: any" }, ...tools.map((x) => ({ id: x, label: "Tool: " + x.replace("mcp__", "") }))]} />
        <input className="tr-find" value={find} onChange={(e) => setFind(e.target.value)} placeholder="Find a step" aria-label="Find a step" />
        {(filtering || minCost > 0) && <button className="tr-link" onClick={() => { setFilter("all"); setTool(""); setFind(""); setMinMs(0); setMinCost(0) }}>Clear · {spanCount} steps</button>}
        <Btn onClick={() => setFolded(folded.size ? new Set() : new Set(b.turns.map((t) => t.id)))}>{folded.size ? "Unfold all" : "Fold all"}</Btn>
      </div>
      <div className="tr-split">
        <Card className="tr-treebox">
          <div className="tr-th"><span>Span</span><span>Timeline, 0 to {duration(b.seconds)}</span><span className="r">Tokens</span><span className="r">Cost</span><span className="r">Time</span></div>
          <div className="tr-rows" role="tree" aria-label="Span tree" tabIndex={0} onKeyDown={onKey}>
            {rows.map((r) => {
              const id = rid(r);
              if (r.k === "s") return <TreeLine key={id} id={id} sel={sel} onSel={setSel} title={`Session ${d.project}`} bold chip={["ss", "k0"]} indent={0} start={0} width={1} tokensText={tokens(outTok)} cost={money(b.cost)} time={duration(b.seconds)} />;
              if (r.k === "t") {
                const t = b.turns[r.t], f = folded.has(r.t);
                return <TreeLine key={id} id={id} sel={sel} onSel={setSel} indent={1} bold chip={["tn", "k0"]} title={`Turn ${r.t + 1}: ${t.prompt.replace(/\n/g, " ")}`} start={t.offset / total} width={t.seconds / total}
                  tokensText={tokens(t.out_tokens)} cost={money(t.cost)} time={duration(t.seconds)} fold={{ closed: f, toggle: () => setFolded((x) => { const n = new Set(x); f ? n.delete(r.t) : n.add(r.t); return n }) }} />;
              }
              const s = b.turns[r.t].spans[r.i];
              return <TreeLine key={id} id={id} sel={sel} onSel={setSel} indent={2} chip={kindOf(s.name, s.failed)} title={s.title} failed={s.failed} slow={s.ms >= 30_000} start={s.offset / total} width={s.ms / 1000 / total} tokensText="" cost="" time={msDuration(s.ms)} />;
            })}
            {rows.length === 1 && <p className="empty">No step matches. Clear the filters to see them all.</p>}
          </div>
        </Card>
        <Inspector d={d} sel={sel} pane={pane} setPane={setPane} />
      </div>
    </div>
  );
}

function TreeLine({ id, sel, onSel, title, bold, chip, indent, start, width, tokensText, cost, time, failed, slow, fold }: {
  id: string; sel: string; onSel: (s: string) => void; title: string; bold?: boolean; chip: [string, string]; indent: number; start: number; width: number;
  tokensText: string; cost: string; time: string; failed?: boolean; slow?: boolean; fold?: { closed: boolean; toggle: () => void };
}) {
  const left = Math.min(Math.max(start, 0), 1) * 100, w = Math.max(0.8, Math.min(width, 1) * 100);
  return (
    <div role="treeitem" aria-selected={sel === id} aria-level={indent + 1} className={"tr-line" + (sel === id ? " on" : "")} onClick={() => onSel(id)}>
      <span className="tr-name" style={{ paddingLeft: indent * 18 }}>
        {fold ? <button className="tr-fold" aria-label={fold.closed ? "Unfold turn" : "Fold turn"} onClick={(e) => { e.stopPropagation(); fold.toggle() }}>{fold.closed ? "▸" : "▾"}</button> : <span className="tr-fold" />}
        <i className={"tr-ic " + chip[1]}>{chip[0]}</i>
        <span className={"tr-title" + (bold ? " b" : "") + (failed ? " bad" : "")} title={title}>{title}</span>
      </span>
      <span className="tr-track"><i className={chip[1] === "bad" ? "bad" : ""} style={{ left: `${Math.min(left, 100 - w)}%`, width: `${w}%` }} /></span>
      <span className="r mono">{tokensText}</span><span className="r mono">{cost}</span><span className={"r mono" + (slow ? " warn" : "")}>{time}</span>
    </div>
  );
}

// MARK: inspector for the picked row

function Inspector({ d, sel, pane, setPane }: { d: Detail; sel: string; pane: "input" | "output" | "details"; setPane: (p: "input" | "output" | "details") => void }) {
  const b = d.detail;
  const [chat, setChat] = useState(true);
  const m = /^t(\d+)s(\d+)$/.exec(sel), tm = /^t(\d+)$/.exec(sel);
  if (m && b.turns[+m[1]]?.spans[+m[2]]) {
    const t = +m[1], s = b.turns[t].spans[+m[2]];
    const json = spanJson(s);
    return (
      <Card pad className="tr-insp">
        <div className="tr-ihead"><i className={"tr-ic big " + kindOf(s.name, s.failed)[1]}>{kindOf(s.name, s.failed)[0]}</i><div><b>{s.name.replace("mcp__", "")}{s.name.toLowerCase() === "bash" ? `: ${s.title}` : ""}</b><small className="faint">Turn {t + 1} of {b.turns.length} · {clock(s.at)}</small></div></div>
        <div className="tr-two"><div className="tr-stat"><span className="faint">Result</span><b className={s.failed ? "bad" : ""}>{s.denied ? "Declined" : s.failed ? "Failed" : "OK"}</b></div><div className="tr-stat"><span className="faint">Duration</span><b className={s.ms >= 30_000 ? "warn" : ""}>{msDuration(s.ms)}</b></div></div>
        <div className="tr-toggles">
          <Seg<"chat" | "json"> value={chat ? "chat" : "json"} onChange={(v) => setChat(v === "chat")} options={[{ id: "chat", label: "Chat" }, { id: "json", label: "JSON" }]} />
          {chat && <Seg value={pane} onChange={setPane} options={[{ id: "input", label: "Input" }, { id: "output", label: "Output" }, { id: "details", label: "Details" }]} />}
        </div>
        {!chat ? <div className="tr-json"><JsonTree value={json} /></div>
          : pane === "details" ? <div><KV k="Tool" v={s.name.replace("mcp__", "")} /><KV k="Started" v={clock(s.at)} /><KV k="Turn" v={`${t + 1} of ${b.turns.length}`} /><KV k="Input size" v={`${int(s.input.length)} characters`} /><KV k="Output size" v={`${int(s.output.length)} characters`} /></div>
          : <><Code text={pretty(pane === "input" ? s.input : s.output)} bad={pane === "output" && s.failed} tall />{pane === "output" && s.output.startsWith("…") && <small className="faint">Showing the end of the output.</small>}</>}
        <div className="acts"><Btn onClick={() => copy(!chat ? JSON.stringify(json, null, 2) : pane === "output" ? s.output : s.input)}>{!chat ? "Copy JSON" : pane === "output" ? "Copy output" : "Copy input"}</Btn>{chat && <Btn onClick={() => copy(JSON.stringify(json, null, 2))}>Copy as JSON</Btn>}</div>
      </Card>
    );
  }
  if (tm && b.turns[+tm[1]]) {
    const t = +tm[1], turn = b.turns[t];
    return (
      <Card pad className="tr-insp">
        <div className="tr-ihead"><i className="tr-ic big k0">tn</i><div><b>Turn {t + 1} of {b.turns.length}</b><small className="faint">{turn.replies} model calls · {turn.spans.length} tool calls</small></div></div>
        <div className="tr-grid4">
          <div className="tr-stat"><span className="faint">Time</span><b>{duration(turn.seconds)}</b></div><div className="tr-stat"><span className="faint">Cost</span><b>{money(turn.cost)}</b></div>
          <div className="tr-stat"><span className="faint">Tokens out</span><b>{tokens(turn.out_tokens)}</b></div><div className="tr-stat"><span className="faint">Tokens read</span><b>{tokens(turn.in_tokens)}</b></div>
          <div className="tr-stat"><span className="faint">Largest request</span><b>{tokens(turn.peak_context)}</b></div><div className="tr-stat"><span className="faint">Memory peak</span><b>{turn.rss_peak ? bytes(turn.rss_peak) : "–"}</b></div>
        </div>
        {turn.spans.some((s) => s.failed) && <Tag tone="red">{turn.spans.filter((s) => s.failed).length} failed</Tag>}
        <Seg<"chat" | "json"> value={chat ? "chat" : "json"} onChange={(v) => setChat(v === "chat")} options={[{ id: "chat", label: "Chat" }, { id: "json", label: "JSON" }]} />
        {chat ? <><span className="faint">You asked</span><Code text={turn.prompt} /><span className="faint">The agent's last reply</span><Code text={turn.reply} /></>
          : <div className="tr-json"><JsonTree value={turnJson(turn, t)} /></div>}
        {turn.rss_peak === null && <small className="faint">Memory is recorded while the Live page is open, so earlier prompts have none.</small>}
      </Card>
    );
  }
  return (
    <Card pad className="tr-insp">
      <div className="tr-ihead"><i className="tr-ic big k0">ss</i><div><b>{d.title}</b><small className="faint">{d.first ? dateTime(d.first) : ""}</small></div></div>
      <div className="tr-grid4">
        <div className="tr-stat"><span className="faint">Working time</span><b>{duration(b.seconds)}</b></div><div className="tr-stat"><span className="faint">Cost</span><b>{money(b.cost)}</b></div>
        <div className="tr-stat"><span className="faint">Turns</span><b>{b.turns.length}</b></div><div className="tr-stat"><span className="faint">Model calls</span><b>{b.model_calls}</b></div>
        <div className="tr-stat"><span className="faint">Tool calls</span><b>{b.tool_calls}</b></div><div className="tr-stat"><span className="faint">Failed</span><b className={b.failed ? "bad" : ""}>{b.failed}</b></div>
      </div>
      <p className="dim">Pick a turn or a tool call to see what went in and what came back. The timeline counts working time only; time you were away is left out.</p>
    </Card>
  );
}

const spanJson = (s: Span) => ({ tool: s.name, title: s.title, input: s.input, output: s.output, failed: s.failed, declined: s.denied, duration_ms: Math.round(s.ms), started: s.at });
const turnJson = (t: Turn, i: number) => ({ turn: i + 1, prompt: t.prompt, reply: t.reply, seconds: t.seconds, cost_usd: t.cost, output_tokens: t.out_tokens, tokens_read: t.in_tokens, model_calls: t.replies, tool_calls: t.spans.length, peak_context: t.peak_context, memory_peak_bytes: t.rss_peak });
/** Tool input that is JSON reads better laid out; anything else stays as it was. */
function pretty(s: string): string { const t = s.trim(); if (!/^[{[]/.test(t)) return s; try { return JSON.stringify(JSON.parse(t), null, 2) } catch { return s } }

// MARK: messages, files, cost

function Messages({ b }: { b: DetailBody }) {
  return (
    <div className="tr-msgs">
      {b.turns.map((t) => (
        <div key={t.id}>
          <div className="tr-bubble mine"><div><b>You</b> <small className="faint">{clock(t.at)}</small></div><p>{t.prompt}</p></div>
          {t.reply && <div className="tr-bubble"><div><b>Agent</b> <small className="faint">{clock(new Date(new Date(t.at).getTime() + t.seconds * 1000).toISOString())}</small></div><p>{t.reply}</p></div>}
        </div>
      ))}
    </div>
  );
}

function Files({ b }: { b: DetailBody }) {
  return (
    <Card>
      <Table rows={b.files} rowKey={(f) => f.path} empty="No file was edited in this session." cols={[
        { id: "f", label: "File", render: (f) => <span className="mono tr-head-trunc" title={f.path}>{f.path}</span>, sort: (a, c) => a.path.localeCompare(c.path) },
        { id: "e", label: "Edits", align: "right", render: (f) => int(f.edits), sort: (a, c) => a.edits - c.edits },
        { id: "a", label: "Added", align: "right", render: (f) => <span className="ok">+{int(f.added)}</span>, sort: (a, c) => a.added - c.added },
        { id: "r", label: "Removed", align: "right", render: (f) => <span className="bad">−{int(f.removed)}</span>, sort: (a, c) => a.removed - c.removed },
      ]} />
      <p className="faint tr-small pad">Counted from the agent's edit tools. Files changed by shell commands are not included.</p>
    </Card>
  );
}

function CostTab({ d }: { d: Detail }) {
  const b = d.detail, top = Math.max(...b.turns.map((t) => t.cost), 1e-4), topTok = Math.max(...b.turns.map((t) => t.out_tokens + t.in_tokens), 1);
  return (
    <div className="tr-cost">
      <div className="tr-totals">
        {[["Estimated cost", money(b.cost), "at list prices"], ["Model calls", int(b.model_calls), ""], ["Tokens out", tokens(b.models.reduce((s, m) => s + m.output, 0)), ""], ["Cached input", tokens(b.models.reduce((s, m) => s + m.cache_read, 0)), ""]]
          .map(([k, v, n]) => <div key={k}><span className="faint">{k}</span><b className="fig">{v}</b>{n && <small className="faint">{n}</small>}</div>)}
      </div>
      <Card>
        <Table rows={b.models} rowKey={(m) => m.model} cols={[
          { id: "m", label: "Model", render: (m) => m.model.replace(/^claude-/, "") },
          { id: "i", label: "Input", align: "right", render: (m) => tokens(m.input) }, { id: "o", label: "Output", align: "right", render: (m) => tokens(m.output) },
          { id: "cr", label: "Cache read", align: "right", render: (m) => tokens(m.cache_read) }, { id: "cw", label: "Cache write", align: "right", render: (m) => tokens(m.cache_write) },
          { id: "c", label: "Cost", align: "right", render: (m) => money(m.cost), sort: (a, c) => a.cost - c.cost },
        ]} />
      </Card>
      <Card>
        <CardHead title="Tokens, cost and memory by prompt" right="Tokens read are uncached input plus cache reads and writes" />
        <div className="tbl-wrap"><table className="tbl">
          <thead><tr><th>Turn</th><th>Prompt</th><th className="right">Tokens read</th><th className="right">Tokens out</th><th className="right">Largest request</th><th className="right">Memory peak</th><th>Cost</th></tr></thead>
          <tbody>{b.turns.map((t) => (
            <tr key={t.id}><td>{t.id + 1}</td><td className="tr-pcell" title={t.prompt}>{t.prompt}</td><td className="right">{tokens(t.in_tokens)}</td><td className="right">{tokens(t.out_tokens)}</td><td className="right">{tokens(t.peak_context)}</td>
              <td className="right">{t.rss_peak ? bytes(t.rss_peak) : "–"}</td><td className="tr-costcell"><Meter value={t.cost / top} /><span>{money(t.cost)}</span><span className="sr">{pct((t.in_tokens + t.out_tokens) / topTok)} of the largest turn</span></td></tr>))}</tbody>
        </table></div>
      </Card>
    </div>
  );
}

