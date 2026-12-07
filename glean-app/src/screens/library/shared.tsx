import { useCallback, useState, type ReactNode } from "react";
import { atLeast, Btn, Confirm, DoneMark, Moving, Tag } from "../../kit";
import { call } from "../../api";
import { ago, bytes } from "../../format";
import type { Outcome, Tier } from "./types";

/** "3 months ago" style, built on the shared `ago` for anything under a month. */
export function since(iso: string | null | undefined, never = "Not recorded"): string {
  if (!iso) return never;
  const d = Math.floor((Date.now() - new Date(iso).getTime()) / 86_400_000);
  if (d < 30) return ago(iso);
  if (d < 365) { const m = Math.round(d / 30); return `${m} month${m === 1 ? "" : "s"} ago`; }
  const y = Math.round(d / 365); return `${y} year${y === 1 ? "" : "s"} ago`;
}

export const plural = (n: number, one: string, many = one + "s") => `${n} ${n === 1 ? one : many}`;
export const tilde = (p: string) => p.replace(/^\/Users\/[^/]+/, "~");

export const TIER_TAG: Record<Tier, { label: string; tone?: "green" | "blue" | "amber" }> = {
  rebuildable: { label: "Rebuildable", tone: "green" },
  onRemote: { label: "On a remote", tone: "blue" },
  onlyHere: { label: "Only here", tone: "amber" },
};
export const TierTag = ({ tier, label }: { tier: Tier; label?: string }) => <Tag tone={TIER_TAG[tier].tone}>{label ?? TIER_TAG[tier].label}</Tag>;

export function Check({ on, onChange, label, disabled }: { on: boolean; onChange: () => void; label: string; disabled?: boolean }) {
  return <input type="checkbox" className="lib-check" checked={on} disabled={disabled} aria-label={label} onChange={onChange} onClick={(e) => e.stopPropagation()} />;
}

/** A set of ids with toggle helpers. */
export function useSet(initial: Iterable<string> = []) {
  const [s, set] = useState<Set<string>>(() => new Set(initial));
  const toggle = useCallback((id: string) => set((p) => { const n = new Set(p); if (n.has(id)) n.delete(id); else n.add(id); return n; }), []);
  const replace = useCallback((ids: Iterable<string>) => set(new Set(ids)), []);
  return { s, toggle, replace, has: (id: string) => s.has(id) };
}

export function Chips<T extends string>({ value, onChange, options, label }: { value: T; onChange: (v: T) => void; options: { id: T; label: string }[]; label: string }) {
  return <div className="lib-chips" role="group" aria-label={label}>{options.map((o) => <button key={o.id} className={o.id === value ? "on" : ""} aria-pressed={o.id === value} onClick={() => onChange(o.id)}>{o.label}</button>)}</div>;
}

export function Meter({ parts }: { parts: { id: string; label: string; value: number; shade: number }[] }) {
  const total = Math.max(1, parts.reduce((a, p) => a + p.value, 0));
  return <svg className="lib-meter" viewBox="0 0 100 3" preserveAspectRatio="none" role="img" aria-label={parts.map((p) => `${p.label} ${bytes(p.value)}`).join(", ")}>
    {(() => { let x = 0; return parts.filter((p) => p.value > 0).map((p) => { const w = (p.value / total) * 100; const r = <rect key={p.id} x={x} y={0} width={Math.max(w - 0.3, 0.2)} height={3} fill="currentColor" opacity={p.shade} />; x += w; return r; }); })()}
  </svg>;
}

/** The two-step removal flow every page shares: ask the core for a dry run, show exactly what would happen, then run it. */
export function useAction(method: string, sample: () => Outcome, onDone: () => void, module = "library") {
  const [plan, setPlan] = useState<{ args: Record<string, unknown>; out: Outcome; sample: boolean } | null>(null);
  const [result, setResult] = useState<Outcome | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [moving, setMoving] = useState<Outcome | null>(null); // what is being removed right now
  const review = async (args: Record<string, unknown>) => {
    setBusy(true); setError(null); setResult(null);
    try { const r = await call<Outcome>(module, method, { ...args, confirm: false }, sample); setPlan({ args, out: r.data, sample: r.sample }); }
    catch (e) { setError(String(e)); } finally { setBusy(false); }
  };
  const run = async () => {
    if (!plan || moving) return;
    const p = plan;
    setPlan(null); setBusy(true); setMoving(p.out);
    try {
      const r = await atLeast(1100, p.sample ? Promise.resolve({ data: { ...p.out, moved: [], freed: 0, confirm: true } as Outcome, sample: true }) : call<Outcome>(module, method, { ...p.args, confirm: true }, sample));
      setResult(r.data); onDone();
    } catch (e) { setError(String(e)); } finally { setBusy(false); setMoving(null); }
  };
  return { plan, result, error, busy, moving, review, run, cancel: () => setPlan(null), clear: () => { setResult(null); setError(null); } };
}
export type Action = ReturnType<typeof useAction>;

export function OutcomeList({ out, limit = 40 }: { out: Outcome; limit?: number }) {
  return <div className="lib-plan">
    <ul>{out.items.slice(0, limit).map((i) => <li key={i.path}><span className="grow"><b>{i.name}</b><small className="mono">{i.command ?? tilde(i.path)}</small></span><span className="num">{i.bytes ? bytes(i.bytes) : ""}</span></li>)}</ul>
    {out.items.length > limit && <p className="dim">and {out.items.length - limit} more</p>}
    {out.skipped.length > 0 && <div className="lib-skipped"><b>Left alone ({out.skipped.length})</b>{out.skipped.slice(0, 6).map((s) => <small key={s.path}>{tilde(s.path)}: {s.reason}</small>)}</div>}
  </div>;
}

/** Confirm dialog + result notice for an `Action`. `trash` says the items go to the Trash; otherwise commands are shown as they are. */
export function ActionUI({ a, title, confirm, trash = true, extra }: { a: Action; title: (o: Outcome) => string; confirm: (o: Outcome) => string; trash?: boolean; extra?: ReactNode }) {
  const out = a.plan?.out;
  return <>
    <Confirm open={!!out && out.items.length > 0} title={out ? title(out) : ""} confirm={out ? confirm(out) : ""} onConfirm={a.run} onCancel={a.cancel}
      body={out && <>
        <p>{!trash ? "Afterward runs exactly these commands." : out.items.some((i) => i.command) ? "Files move to the Trash, so you can put them back from there. Lines that show a command run exactly that command." : "Everything moves to the Trash, so you can put it back from there. Space returns when the Trash is emptied."}</p>
        {a.plan?.sample && <p className="lib-note">Sample data: confirming here removes nothing.</p>}
        {extra}
        <OutcomeList out={out} />
      </>} />
    <Confirm open={!!out && out.items.length === 0} title="Nothing to remove" confirm="OK" onConfirm={a.cancel} onCancel={a.cancel}
      body={out && <><p>Every item you chose is protected, open, or already gone.</p><OutcomeList out={out} /></>} />
    {a.moving && <div className="scrim center"><div className="modal card pad"><Moving title={trash ? `Moving ${bytes(a.moving.bytes)} to the Trash` : `Removing ${bytes(a.moving.bytes)}`} note={`${plural(a.moving.items.length, "item")}. This can take a moment.`} /></div></div>}
    {a.error && <div className="sample" role="alert">{a.error}</div>}
    {a.result && <ResultNote r={a.result} trash={trash} onClose={a.clear} />}
  </>;
}

export function ResultNote({ r, trash, onClose }: { r: Outcome; trash: boolean; onClose: () => void }) {
  const ok = r.moved.length;
  return <div className="lib-result" role="status">
    {ok > 0 && <DoneMark size={28} />}
    <span>{ok > 0 ? <><b>{trash ? `Moved ${plural(ok, "item")} to the Trash` : `Removed ${plural(ok, "item")}`}</b> · {bytes(r.freed)}.{trash ? " Space comes back when the Trash is emptied." : ""}</> : <b>Sample run: nothing was removed.</b>}
      {r.failed.length > 0 && <> {plural(r.failed.length, "item")} could not be removed: {r.failed.slice(0, 2).map((f) => f.reason).join(" ")}</>}</span>
    <Btn onClick={onClose}>Dismiss</Btn>
  </div>;
}

export const sampleOutcome = (items: { name: string; path: string; kind: string; bytes: number; command?: string }[]): Outcome =>
  ({ confirm: false, items, bytes: items.reduce((a, i) => a + i.bytes, 0), moved: [], freed: 0, failed: [], skipped: [] });

export function SearchBox({ value, onChange, label }: { value: string; onChange: (v: string) => void; label: string }) {
  return <input className="search" type="search" placeholder={label} aria-label={label} value={value} onChange={(e) => onChange(e.target.value)} />;
}

/** A thin neutral bar for a 0..1 share. */
export const Bar0 = ({ value }: { value: number }) => <span className="lib-bar0" aria-hidden="true"><i style={{ width: `${Math.max(1, Math.min(100, value * 100))}%` }} /></span>;
