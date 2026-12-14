import { useCallback, useRef, useState, type ReactNode } from "react";
import { Btn, Confirm, Drawer, HowToRemove, Tag } from "../../kit";
import { dropRun, keepRun, Removal, type Run } from "../../removal";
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

/** Docker names unnamed things with 64 hex digits; the first twelve are what Docker itself shows. */
export const shortName = (n: string) => n.replace(/(?:sha256:)?\b([0-9a-f]{12})[0-9a-f]{20,}\b/g, "$1…");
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
export function useAction(method: string, sample: () => Outcome, onDone: () => void, module = "library", choosable = true) {
  const [plan, setPlan] = useState<{ args: Record<string, unknown>; out: Outcome; sample: boolean } | null>(null);
  const [progress, setProgress] = useState<(Run & { sample: boolean; trash: boolean }) | null>(null); // what is being removed, and how it went
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Where a choice exists, every review starts on deleting for good.
  const [permanent, setPermanent] = useState(true);
  // Closing the drawer does not stop the removal; it carries on, listed in the sidebar.
  const [hidden, setHidden] = useState(false);
  const away = useRef(false);
  const hide = (v: boolean) => { away.current = v; setHidden(v); };
  const review = async (args: Record<string, unknown>) => {
    setBusy(true); setError(null); setProgress(null); setPermanent(true);
    try { const r = await call<Outcome>(module, method, { ...args, confirm: false }, sample); setPlan({ args, out: r.data, sample: r.sample }); }
    catch (e) { setError(String(e)); } finally { setBusy(false); }
  };
  const run = async () => {
    if (!plan || busy) return;
    const p = plan;
    const forGood = choosable && permanent, trash = choosable && !permanent;
    hide(false);
    const started = { since: Date.now(), taskKey: `${module}.${method}`, sample: p.sample, trash, result: null,
      items: p.out.items.map((i) => ({ id: i.path, name: shortName(i.name), detail: shortName(i.command ?? tilde(i.path)), bytes: i.bytes })),
      skipped: p.out.skipped.map((s) => ({ name: tilde(s.path), why: s.reason })) };
    setPlan(null); setBusy(true); setProgress(started); keepRun(started, trash);
    try {
      let why: Record<string, string> = {}, freed = p.out.bytes;
      if (!p.sample) {
        const r = (await call<Outcome>(module, method, { ...p.args, permanent: forGood, confirm: true }, sample)).data;
        const failed = new Map(r.failed.map((f) => [f.path, f.reason]));
        for (const i of started.items) if (!r.moved.includes(i.id)) why[i.id] = failed.get(i.id) ?? "It was not moved.";
        freed = r.freed;
      }
      keepRun({ ...started, result: { why, freed } }, trash);
      setProgress(away.current ? null : { ...started, result: { why, freed } }); onDone();
    } catch (e) { setError(String(e)); setProgress(null); dropRun(started.taskKey); } finally { setBusy(false); }
  };
  return { plan, progress, error, busy, hidden, hide, choosable, permanent, setPermanent, review, run, cancel: () => setPlan(null), clear: () => { setProgress(null); setError(null); } };
}
export type Action = ReturnType<typeof useAction>;

const GROUPS: Record<string, string> = { volumes: "Volumes", containers: "Stopped containers", images: "Images", builder: "Build cache" };

/** What would go, by kind, biggest first; things that cannot be rebuilt (volumes) lead. */
export function OutcomeList({ out, commands }: { out: Outcome; commands?: boolean }) {
  const [show, setShow] = useState(false);
  const groups = [...out.items.reduce((m, i) => m.set(i.kind, [...(m.get(i.kind) ?? []), i]), new Map<string, Outcome["items"]>())]
    .map(([kind, items]) => ({ kind, items: [...items].sort((a, b) => b.bytes - a.bytes), bytes: items.reduce((a, i) => a + i.bytes, 0) }))
    .sort((a, b) => Number(b.kind === "volumes") - Number(a.kind === "volumes") || b.bytes - a.bytes);
  return <div className={"lib-plan" + (show ? " full" : "")}>
    {commands && out.items.length > 0 && <button className="lib-toggle" aria-pressed={show} onClick={() => setShow(!show)}>{show ? "Hide commands" : "Show commands"}</button>}
    {groups.map((g) => (
      <section key={g.kind} className={g.kind === "volumes" ? "gone" : ""}>
        <h4><span>{GROUPS[g.kind] ?? g.kind} <small>{g.items.length}</small></span>{g.kind === "volumes" && <em>Deleted for good</em>}<span className="num">{g.bytes ? bytes(g.bytes) : ""}</span></h4>
        <ul>{g.items.map((i) => {
          const line = commands ? (show ? i.command : null) : i.command ?? tilde(i.path);
          return <li key={i.path}><span className="grow"><b title={i.name}>{shortName(i.name)}</b>{line && <small className="mono" title={line}>{line}</small>}</span><span className="num">{i.bytes ? bytes(i.bytes) : "–"}</span></li>;
        })}</ul>
      </section>
    ))}
    {out.skipped.length > 0 && <div className="lib-skipped"><b>Left alone ({out.skipped.length})</b>{out.skipped.slice(0, 6).map((s) => <small key={s.path}>{shortName(tilde(s.path))}: {s.reason}</small>)}</div>}
  </div>;
}

/** Confirm dialog + result notice for an `Action`. Actions with no choice (Docker) pass `confirm` and show their commands as they are. */
export function ActionUI({ a, title, confirm, extra }: { a: Action; title: (o: Outcome) => string; confirm?: (o: Outcome) => string; extra?: ReactNode }) {
  const out = a.plan?.out;
  const commands = out?.items.some((i) => i.command) ?? false;
  const label = (o: Outcome) => confirm ? confirm(o) : a.permanent ? `Delete ${bytes(o.bytes)} permanently` : `Move ${bytes(o.bytes)} to the Trash`;
  const volumes = out?.items.filter((i) => i.kind === "volumes").length ?? 0;
  // Agreeing is about this plan: another plan asks again.
  const [agreed, setAgreed] = useState<Outcome | null>(null);
  return <>
    <Confirm open={!!out && out.items.length > 0} wide title={out ? title(out) : ""} confirm={out ? label(out) : ""} onConfirm={a.run} onCancel={a.cancel}
      blocked={volumes > 0 && agreed !== out}
      aside={volumes > 0 && <label className="lib-agree"><input type="checkbox" className="lib-check" checked={agreed === out} onChange={(e) => setAgreed(e.target.checked ? out! : null)} />
        <span>Delete the data in {plural(volumes, "volume")} for good. It cannot be restored.</span></label>}
      body={out && <>
        {a.choosable ? <><HowToRemove permanent={a.permanent} onChange={a.setPermanent} />{commands && <p>Lines that show a command run exactly that command, and cannot be undone either way.</p>}</>
          : <p>Afterward runs one docker command for each item below.</p>}
        {a.plan?.sample && <p className="lib-note">Sample data: confirming here removes nothing.</p>}
        {extra}
        <OutcomeList out={out} commands={!a.choosable} />
      </>} />
    <Confirm open={!!out && out.items.length === 0} title="Nothing to remove" confirm="OK" onConfirm={a.cancel} onCancel={a.cancel}
      body={out && <><p>Every item you chose is protected, open, or already gone.</p><OutcomeList out={out} /></>} />
    <Drawer open={!!a.progress && !a.hidden} onClose={() => (a.progress?.result ? a.clear() : a.hide(true))} title="Cleanup">
      {a.progress && <>
        {!a.progress.result && <p className="faint">You can close this. Removing carries on and stays in the sidebar.</p>}
        <Removal run={a.progress} trash={a.progress.trash}>
          <p className="dim">{a.progress.sample ? "Sample data: nothing was removed." : a.progress.trash ? "Space comes back when the Trash is emptied. Put Back in the Trash undoes it." : a.choosable ? "Deleted for good. There is nothing in the Trash to put back." : "These cannot be put back from the Trash."}</p>
          <div className="acts end"><Btn primary onClick={a.clear}>Done</Btn></div>
        </Removal>
      </>}
    </Drawer>
    {a.progress && a.hidden && !a.progress.result && <div className="lib-running" role="status"><span>Removing {plural(a.progress.items.length, "item")}…</span><Btn onClick={() => a.hide(false)}>Show</Btn></div>}
    {a.error && <div className="sample" role="alert">{a.error}</div>}
  </>;
}

export const sampleOutcome = (items: { name: string; path: string; kind: string; bytes: number; command?: string }[]): Outcome =>
  ({ confirm: false, items, bytes: items.reduce((a, i) => a + i.bytes, 0), moved: [], freed: 0, failed: [], skipped: [] });

export function SearchBox({ value, onChange, label }: { value: string; onChange: (v: string) => void; label: string }) {
  return <input className="search" type="search" placeholder={label} aria-label={label} value={value} onChange={(e) => onChange(e.target.value)} />;
}

/** A thin neutral bar for a 0..1 share. */
export const Bar0 = ({ value }: { value: number }) => <span className="lib-bar0" aria-hidden="true"><i style={{ width: `${Math.max(1, Math.min(100, value * 100))}%` }} /></span>;
