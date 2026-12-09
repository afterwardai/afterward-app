// One session in full: the steps the agent took and why, then the conversation, the files and the cost.
import { Loading } from "../../brand";
import { useState } from "react";
import { Btn, Card, CardHead, Confirm, Seg, Table, Tag, useLoad } from "../../kit";
import { Markdown } from "../../Markdown";
import { bytes, tokens } from "../../format";
import { clock, copy, duration, int, money, pct, shortPath } from "./fmt";
import { tr } from "./api";
import { sampleDetail } from "./sample";
import { Meter } from "./parts";
import { CompareModal } from "./Compare";
import { ShareModal } from "./Dialogs";
import { SessionPane, Steps } from "./Steps";
import { Timeline } from "./Timeline";
import type { Filter } from "./layout";
import { AgentLink, ProjectLink } from "../../links";
import type { Detail, DetailBody, Note, SessionRow } from "./types";

type Tab = "summary" | "timeline" | "trace" | "messages" | "files" | "cost";

interface Props { row: SessionRow; others: SessionRow[]; onNote: (id: string, n: Note) => void; onTrashed: () => void; toast: (t: string) => void }

export function TraceView({ row, others, onNote, onTrashed, toast }: Props) {
  const file = row.id;
  const state = useLoad(() => tr<Detail>("detail", { file }, () => sampleDetail(file)), [file]);
  const [tab, setTab] = useState<Tab>("summary");
  const [sel, setSel] = useState<string>("s");
  const [filter, setFilter] = useState<Filter>("all");
  const [dialog, setDialog] = useState<null | "share" | "compare" | "trash">(null);
  const d = state.data;
  const act = (method: string, ok: string) => tr<{ path?: string }>(method, { file }, () => ({ path: "~/Downloads/sample" })).then((r) => toast(r.data.path ? `${ok} ${shortPath(r.data.path)}` : ok)).catch((e) => toast(String(e)));
  const title = row.title.replace(/^Background \([^)]*\):\s*/, "");
  const t = row.trace, cost = d?.cost ?? row.cost, usual = d?.usual_cost ?? 0;
  const failed = d?.detail.failed ?? t?.tool_errors ?? 0;
  const flags: string[] = [];
  if (t && t.loops > 0) flags.push(`Looped ${t.loops}×`);
  if (t && t.peak_context > 150_000) flags.push("Long context");
  if (usual > 0 && cost > usual * 2) flags.push(`${(cost / usual).toFixed(1)}× your usual cost`);

  return (
    <div className={"tr-detail" + (tab === "trace" ? " fill" : "")}>
      <div className="tr-dhead">
        <div className="tr-titlerow">
          <h2 title={row.title}>{title}</h2>
          <div className="tr-actions">
            <Btn icon="play" primary disabled={!row.resumable} title={row.resumable ? "Opens Terminal in this folder and resumes the session" : "The folder is gone, or this agent cannot be resumed from here"} onClick={() => tr("resume", { file }, () => ({})).then(() => toast("Opening Terminal")).catch((e) => toast(String(e)))}>Resume</Btn>
            <details className="tr-menu" onClick={(e) => { if ((e.target as HTMLElement).closest("button")) e.currentTarget.open = false }}>
              <summary className="btn" aria-label="More actions">More</summary>
              <div>
                <button onClick={() => setDialog("compare")}>Compare with another session</button>
                <button onClick={() => setDialog("share")} disabled={row.agent !== "Claude"}>Share a redacted copy</button>
                <button onClick={() => act("export_markdown", "Saved")} disabled={row.agent !== "Claude" && row.agent !== "OpenCode"}>Export Markdown</button>
                {row.agent !== "OpenCode" && <button onClick={() => act("reveal", "Revealed")}>Reveal log</button>}
                <button onClick={() => { copy(row.session_id); toast("Session ID copied") }}>Copy session ID</button>
                {row.agent !== "OpenCode" && <button className="bad" onClick={() => setDialog("trash")}>Move log to Trash…</button>}
              </div>
            </details>
          </div>
        </div>
        <div className="tr-meta-line">
          <AgentLink name={row.agent} size={14} /><ProjectLink name={row.project} />
          {row.branch && <span className="mono">{row.branch}</span>}
          <span className={row.outcome.tone === "blue" ? "tr-live" : ""}>{row.outcome.label}</span>
          {d && <span>{duration(d.detail.seconds)}, {money(d.detail.cost)}</span>}
          {failed > 0 && <button className="tr-flag bad" onClick={() => { setTab("trace"); setFilter("failed") }}>{failed} failed</button>}
          {flags.map((f) => <span key={f} className="tr-flag">{f}</span>)}
          {!row.folder_exists && <span className="tr-flag">Folder deleted</span>}
        </div>
      </div>
      {state.error ? <Card pad>{state.error}</Card> : !d ? <Loading label="Reading the session's log…" /> : (
        <>
          <div className="tr-bar">
            {d.readable && <div className="tr-tabs"><Seg<Tab> value={tab} onChange={setTab} options={[{ id: "summary", label: "Summary" }, { id: "timeline", label: "Timeline" }, { id: "trace", label: "Steps" }, { id: "messages", label: "Messages" }, { id: "files", label: `Files ${d.detail.files.length}` }, { id: "cost", label: "Cost" }]} /></div>}
            <Annotate file={file} note={d.note ?? row.note} onNote={onNote} />
          </div>
          {!d.readable ? <Card pad><b>Steps are available for Claude Code and OpenCode sessions</b><p className="dim">Everything in the list comes from {row.agent}'s own history: {int(row.tokens)} tokens, {money(row.cost)} at list prices. Its steps and messages are not recorded in a form that can be read in full.</p></Card> : <>
            {tab === "summary" && <div className="trs-pane tr-summary"><SessionPane d={d} jump={(id) => { setSel(id); setFilter("all"); setTab("trace") }} produced={<Produced d={d} open={(url) => tr("open_pr", { file, url }, () => ({})).catch((e) => toast(String(e)))} />} /></div>}
            {tab === "timeline" && <Timeline d={d} open={(id) => { setSel(id); setFilter("all"); setTab("trace") }} />}
            {tab === "trace" && <Steps d={d} sel={sel} setSel={setSel} filter={filter} setFilter={setFilter} />}
            {tab === "messages" && <Messages b={d.detail} />}
            {tab === "files" && <Files b={d.detail} />}
            {tab === "cost" && <CostTab d={d} />}
          </>}
        </>
      )}
      {dialog === "share" && <ShareModal file={file} onClose={() => setDialog(null)} />}
      {dialog === "compare" && <CompareModal row={row} others={others} onClose={() => setDialog(null)} />}
      <Confirm open={dialog === "trash"} title="Move this session log to the Trash?" confirm="Move to Trash" onCancel={() => setDialog(null)}
        body={<>{title}. The log is {bytes(row.bytes)}. You can put it back from the Trash. Nothing else is touched.</>}
        onConfirm={() => { setDialog(null); tr("trash_log", { file, confirm: true }, () => ({})).then(() => { toast("Moved to the Trash"); onTrashed() }).catch((e) => toast(String(e))) }} />
    </div>
  );
}

// MARK: what it produced

const PR_STATE: Record<string, { label: string; tone?: "green" | "blue" | "amber" }> = { MERGED: { label: "Merged", tone: "green" }, OPEN: { label: "Open", tone: "blue" }, CLOSED: { label: "Closed", tone: "amber" } };

function Produced({ d, open }: { d: Detail; open: (url: string) => void }) {
  const { prs, commits, pushed } = d.made;
  const some = `${commits} commit${commits === 1 ? "" : "s"}`;
  return (
    <section><h3>What it produced</h3>
      {prs.map((p) => { const s = PR_STATE[p.state] ?? { label: "State unknown" };
        return <div className="tr-pr" key={p.url}><b>Pull request #{p.number}</b><Tag tone={s.tone}>{s.label}</Tag><Btn onClick={() => open(p.url)}>Open on GitHub</Btn></div>; })}
      <p className="tr-made">{commits > 0 ? `${some}, ${pushed ? "pushed" : "not pushed by this session"}.` : prs.length ? "No commit command was recorded." : d.detail.files.length ? "Files were edited and nothing was committed." : "No files were edited."}</p>
    </section>
  );
}

// MARK: your own marks

function Annotate({ file, note, onNote }: { file: string; note: Note; onNote: (id: string, n: Note) => void }) {
  const [open, setOpen] = useState(false);
  const [tag, setTag] = useState("");
  const [text, setText] = useState<string | null>(null);
  const set = (patch: Partial<Note>) => tr<Note>("note_set", { id: file, ...patch }, () => ({ ...note, ...patch })).then((r) => onNote(file, r.data));
  return (
    <>
      <div className="tr-marks" role="group" aria-label="Your marks">
        {note.tags.map((x) => <Tag key={x} tone="blue">{x}</Tag>)}
        <button className={"tr-icon" + (note.verdict === 1 ? " on" : "")} aria-pressed={note.verdict === 1} title="Good run" onClick={() => set({ verdict: note.verdict === 1 ? 0 : 1 })}>Good</button>
        <button className={"tr-icon" + (note.verdict === -1 ? " on bad" : "")} aria-pressed={note.verdict === -1} title="Bad run" onClick={() => set({ verdict: note.verdict === -1 ? 0 : -1 })}>Bad</button>
        <button className={"tr-icon" + (note.starred ? " on" : "")} aria-pressed={note.starred} title="Star to find it again" onClick={() => set({ starred: !note.starred })}>{note.starred ? "Starred" : "Star"}</button>
        <button className={"tr-icon" + (open || note.text || note.tags.length ? " on" : "")} aria-expanded={open} onClick={() => setOpen(!open)}>Note</button>
      </div>
      {open && (
        <div className="tr-note">
          <div className="tr-tagrow">
            <input value={tag} onChange={(e) => setTag(e.target.value)} placeholder="Add a tag and press return" aria-label="Add a tag"
              onKeyDown={(e) => { if (e.key === "Enter" && tag.trim()) { set({ tags: [...note.tags, tag.trim()] }); setTag("") } }} />
            {note.tags.map((x) => <button key={x} className="tr-chip" title="Remove this tag" onClick={() => set({ tags: note.tags.filter((y) => y !== x) })}>{x} ×</button>)}
          </div>
          <textarea value={text ?? note.text} onChange={(e) => setText(e.target.value)} onBlur={() => { if (text !== null && text !== note.text) set({ text }); setText(null) }} rows={3} placeholder="A note on this run" aria-label="Your note on this run" />
          <small className="faint">Saved on this Mac only.</small>
        </div>
      )}
    </>
  );
}

// MARK: messages, files, cost

function Messages({ b }: { b: DetailBody }) {
  return (
    <div className="tr-msgs">
      {b.turns.map((t) => (
        <div key={t.id}>
          <div className="tr-bubble mine"><div><b>You</b> <small className="faint">{clock(t.at)}</small></div><p>{t.prompt}</p></div>
          {t.reply && <div className="tr-bubble"><div><b>Agent</b> <small className="faint">{clock(new Date(new Date(t.at).getTime() + t.seconds * 1000).toISOString())}</small></div><Markdown text={t.reply} /></div>}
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

