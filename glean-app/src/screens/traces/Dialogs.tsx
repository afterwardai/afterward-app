import { Loading } from "../../brand";
import { useState } from "react";
import { Btn, Tag, useLoad } from "../../kit";
import { tokens } from "../../format";
import { dateTime, duration, int, money, shortPath } from "./fmt";
import { tr } from "./api";
import { Modal, Sel, Toast } from "./parts";
import type { SessionRow, ShareScan } from "./types";

/** Scan the conversation for private-looking text, then save a redacted copy. Nothing is uploaded. */
export function ShareModal({ file, onClose }: { file: string; onClose: () => void }) {
  const state = useLoad(() => tr<ShareScan>("share_scan", { file }, () => ({ empty: false, found: [
    { id: "key", label: "API key", tone: "red", count: 2, sample: "sk-abc…••••••" }, { id: "email", label: "Email", tone: "amber", count: 3, sample: "alex@…••••••" }, { id: "home", label: "Home path", tone: "gray", count: 41, sample: "/Users/you" }] })), [file]);
  const [off, setOff] = useState<Set<string>>(new Set());
  const [saved, setSaved] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const found = state.data?.found ?? [];
  const on = found.map((f) => f.id).filter((id) => !off.has(id));
  const save = () => tr<{ path: string }>("share_save", { file, kinds: on }, () => ({ path: "~/Downloads/session-sample.md" })).then((r) => setSaved(shortPath(r.data.path))).catch((e) => setErr(String(e)));
  return (
    <Modal title="Share this session" onClose={onClose} wide>
      <p className="dim">Saves your prompts, the agent's replies and the commands it ran as a Markdown file in Downloads. Nothing is uploaded. File contents and tool output are left out.</p>
      {state.error ? <p className="bad">{state.error}</p> : !state.data ? <Loading compact label="Reading the session…" /> : state.data.empty ? <p>This log has no conversation in it.</p> : (
        <>
          <b>{found.length === 0 ? "Nothing that looks private was found" : "Found in the conversation, and replaced in the copy"}</b>
          {found.map((f) => (
            <label className="tr-found" key={f.id}>
              <input type="checkbox" checked={!off.has(f.id)} onChange={() => setOff((s) => { const n = new Set(s); n.has(f.id) ? n.delete(f.id) : n.add(f.id); return n })} />
              <Tag tone={f.tone === "red" ? "red" : f.tone === "amber" ? "amber" : undefined}>{f.label}</Tag><span className="mono grow">{f.sample}</span><span className="faint">{int(f.count)} place{f.count === 1 ? "" : "s"}</span>
            </label>
          ))}
          <small className="faint">These are pattern matches, not a guarantee. Read the file before you send it.</small>
        </>
      )}
      {err && <p className="bad">{err}</p>}
      {saved && <p>Saved to <span className="mono">{saved}</span></p>}
      <div className="acts"><Btn onClick={onClose}>Close</Btn><Btn icon="export" primary disabled={!state.data || state.data.empty} onClick={save}>Save redacted copy</Btn></div>
    </Modal>
  );
}

/** This session beside another one of yours. */
export function CompareModal({ row, others, onClose }: { row: SessionRow; others: SessionRow[]; onClose: () => void }) {
  const list = others.filter((o) => o.id !== row.id && o.cost > 0).sort((a, b) => Number(b.project === row.project) - Number(a.project === row.project)).slice(0, 25);
  const [pick, setPick] = useState(list[0]?.id ?? "");
  const other = list.find((o) => o.id === pick);
  const span = (s: SessionRow) => duration((new Date(s.last).getTime() - new Date(s.first).getTime()) / 1000);
  type R = [string, string, string, boolean | null];
  const rows: R[] = other ? [
    ["Cost", money(row.cost), money(other.cost), row.cost < other.cost],
    ["Start to finish", span(row), span(other), new Date(row.last).getTime() - new Date(row.first).getTime() < new Date(other.last).getTime() - new Date(other.first).getTime()],
    ["Tokens", tokens(row.tokens), tokens(other.tokens), row.tokens < other.tokens],
    ...(row.trace && other.trace ? ([
      ["Prompts from you", int(row.trace.prompts), int(other.trace.prompts), row.trace.prompts < other.trace.prompts],
      ["Tool calls", int(row.trace.tool_calls), int(other.trace.tool_calls), row.trace.tool_calls < other.trace.tool_calls],
      ["Failed tool calls", int(row.trace.tool_errors), int(other.trace.tool_errors), row.trace.tool_errors < other.trace.tool_errors],
      ["Files changed", int(row.trace.files), int(other.trace.files), null],
      ["Peak context", tokens(row.trace.peak_context), tokens(other.trace.peak_context), row.trace.peak_context < other.trace.peak_context],
    ] as R[]) : []),
  ] : [];
  return (
    <Modal title="Compare" onClose={onClose} wide>
      <div className="tr-cmp-pick"><span className="dim">This session beside another</span>
        {list.length > 0 && <Sel label="Compare with" value={pick} onChange={setPick} options={list.map((o) => ({ id: o.id, label: (o.title || o.project).slice(0, 70) }))} />}</div>
      {!other ? <p className="dim">There is no other session to compare with yet.</p> : (
        <>
          <div className="tr-cmp-sides">{[row, other].map((s) => <div key={s.id} className="tr-cmp-side"><div className="tr-badges"><Tag>{s.agent}</Tag><Tag tone={s.outcome.tone === "blue" ? "blue" : undefined}>{s.outcome.label}</Tag></div><b>{s.title}</b><small className="faint">{s.project} · {dateTime(s.last)}</small></div>)}</div>
          <div className="tr-cmp">{rows.map(([k, a, b, lower]) => <div className="tr-cmp-row" key={k}><span>{k}</span><span className={lower === true ? "win" : ""}>{a}</span><span className={lower === false ? "win" : ""}>{b}</span></div>)}</div>
          {!(row.trace && other.trace) && <small className="faint">Tool calls, failures and context are shown when both are Claude Code sessions.</small>}
          <small className="faint">Lower is better for cost, time, tokens, prompts, failures and context.</small>
        </>
      )}
      <Toast text={null} />
    </Modal>
  );
}
