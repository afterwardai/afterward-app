import { Loading } from "../../brand";
import { useState } from "react";
import { Btn, Tag, useLoad } from "../../kit";
import { int, shortPath } from "./fmt";
import { tr } from "./api";
import { Modal } from "./parts";
import type { ShareScan } from "./types";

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
