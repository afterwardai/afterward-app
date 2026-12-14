// Shared UI kit. Screens compose these; do not restyle them per screen.
import { Loading } from "./brand";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { Ico, iconFor, type IconName } from "./icons";
import { Spark } from "./Spark";
import { read, remembered } from "./api";

export const Card = ({ children, pad, className = "" }: { children: ReactNode; pad?: boolean; className?: string }) =>
  <section className={`card ${pad ? "pad" : ""} ${className}`}>{children}</section>;

export const CardHead = ({ title, right }: { title: ReactNode; right?: ReactNode }) =>
  <div className="ch"><b className="with-ico"><Ico name={iconFor(title)} />{title}</b>{right && <span className="faint">{right}</span>}</div>;

export const Tag = ({ children, tone }: { children: ReactNode; tone?: "amber" | "red" | "green" | "blue" }) =>
  <span className={`tag ${tone ?? ""}`}>{children}</span>;

/** The one button. `busy` keeps full colour, moves the icon and stops a second click. */
export const Btn = ({ children, onClick, primary, danger, disabled, title, icon, busy }: { children: ReactNode; onClick?: () => void; primary?: boolean; danger?: boolean; disabled?: boolean; title?: string; icon?: IconName; busy?: boolean }) =>
  <button className={`btn ${primary ? "primary" : ""} ${danger ? "danger" : ""} ${busy ? `busy busy-${icon}` : ""}`} onClick={onClick} disabled={disabled || busy} aria-busy={busy || undefined} title={title} aria-label={children ? undefined : title}>
    {icon && <Ico name={icon} size={15} />}{children}</button>;

const still = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Counts from the number on screen to the new one, so a rescan or cleanup shows what changed. */
export function useCountUp(value: number, ms = 600) {
  const [shown, setShown] = useState(value);
  const from = useRef(value);
  useEffect(() => {
    const start = from.current;
    if (start === value) return;
    if (still()) { from.current = value; setShown(value); return; }
    const t0 = performance.now(); let raf = 0;
    const step = (t: number) => {
      const k = Math.min(1, (t - t0) / ms);
      from.current = start + (value - start) * (1 - (1 - k) ** 3);
      setShown(from.current);
      if (k < 1) raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    // A hidden window gets no frames, so make sure the real number lands anyway.
    const done = setTimeout(() => { from.current = value; setShown(value); }, ms + 100);
    return () => { cancelAnimationFrame(raf); clearTimeout(done); };
  }, [value, ms]);
  return shown;
}

/** Keeps a step the person asked for on screen long enough to be seen, even when it returns at once. */
export const atLeast = async <T,>(ms: number, work: Promise<T>): Promise<T> =>
  (await Promise.all([work, new Promise((r) => setTimeout(r, ms))]))[0];

export const Bar = ({ value, tone }: { value: number; tone?: "amber" | "red" }) =>
  <span className={`bar ${tone ?? ""}`}><i style={{ width: `${Math.max(0, Math.min(100, value * 100))}%` }} /></span>;

export function PageHead({ title, subtitle, actions }: { title: string; subtitle?: string; actions?: ReactNode }) {
  return <header className="phead"><div><h1 className="lead">{title}</h1>{subtitle && <p className="dim">{subtitle}</p>}</div>{actions && <div className="acts">{actions}</div>}</header>;
}

export function Seg<T extends string>({ value, onChange, options }: { value: T; onChange: (v: T) => void; options: { id: T; label: string; icon?: IconName; lead?: ReactNode }[] }) {
  return <div className="seg" role="tablist">{options.map((o) => <button key={o.id} role="tab" aria-selected={o.id === value} className={o.id === value ? "on" : ""} onClick={() => onChange(o.id)}>{o.icon && <Ico name={o.icon} size={14} />}{o.lead}{o.label}</button>)}</div>;
}

export interface Stat { label: string; value: ReactNode; note?: ReactNode; series?: number[] }
export function StatStrip({ stats }: { stats: Stat[] }) {
  return <Card className="strip" ><>{stats.map((s) => (
    <div className="tile" key={s.label}><span className="faint with-ico"><Ico name={iconFor(s.label)} size={14} />{s.label}</span><span className="fig">{s.value}</span>{s.note && <span className="dim">{s.note}</span>}
      {s.series ? <Spark values={s.series} color="var(--ink-spark)" /> : null}</div>))}</></Card>;
}

export interface Col<R> { id: string; label: string; render: (r: R) => ReactNode; sort?: (a: R, b: R) => number; align?: "right"; width?: string }
export function Table<R>({ cols, rows, rowKey, onRow, selected, empty }: { cols: Col<R>[]; rows: R[]; rowKey: (r: R) => string; onRow?: (r: R) => void; selected?: string | null; empty?: ReactNode }) {
  const [sort, setSort] = useState<{ id: string; dir: 1 | -1 } | null>(null);
  const col = sort && cols.find((c) => c.id === sort.id);
  const list = col?.sort ? [...rows].sort((a, b) => col.sort!(a, b) * sort!.dir) : rows;
  if (!rows.length) return <div className="empty">{empty ?? "Nothing here yet."}</div>;
  return (
    <div className="tbl-wrap"><table className="tbl">
      <thead><tr>{cols.map((c) => (
        <th key={c.id} className={c.align} style={{ width: c.width }} aria-sort={sort?.id === c.id ? (sort.dir === 1 ? "ascending" : "descending") : undefined}>
          {c.sort ? <button onClick={() => setSort(sort?.id === c.id ? { id: c.id, dir: sort.dir === 1 ? -1 : 1 } : { id: c.id, dir: -1 })}>{c.label}{sort?.id === c.id ? (sort.dir === 1 ? " ↑" : " ↓") : ""}</button> : c.label}
        </th>))}</tr></thead>
      <tbody>{list.map((r) => <tr key={rowKey(r)} className={(onRow ? "click " : "") + (selected === rowKey(r) ? "on" : "")} onClick={onRow && (() => onRow(r))}>
        {cols.map((c) => <td key={c.id} className={c.align}>{c.render(r)}</td>)}</tr>)}</tbody>
    </table></div>
  );
}

export function Drawer({ open, onClose, title, children, narrow }: { open: boolean; onClose: () => void; title: ReactNode; children: ReactNode; narrow?: boolean }) {
  useEffect(() => { if (!open) return; const h = (e: KeyboardEvent) => e.key === "Escape" && onClose(); window.addEventListener("keydown", h); return () => window.removeEventListener("keydown", h); }, [open, onClose]);
  if (!open) return null;
  return <div className="scrim" onClick={onClose}><aside className={narrow ? "drawer narrow" : "drawer"} onClick={(e) => e.stopPropagation()} role="dialog" aria-label="Details">
    <div className="dh"><b>{title}</b><Btn onClick={onClose}>Close</Btn></div><div className="db">{children}</div></aside></div>;
}

/** Modal for any destructive step. The caller states exactly what happens and whether it can be undone.
 *  Title and buttons stay put; only the body scrolls. `aside` sits above the buttons; `blocked` holds the action back. */
export function Confirm({ open, title, body, confirm, onConfirm, onCancel, wide, aside, blocked, safe }: { open: boolean; title: string; body: ReactNode; confirm: string; onConfirm: () => void; onCancel: () => void; wide?: boolean; aside?: ReactNode; blocked?: boolean; /** Nothing is removed, so the button is not red. */ safe?: boolean }) {
  useEffect(() => { if (!open) return; const h = (e: KeyboardEvent) => e.key === "Escape" && onCancel(); window.addEventListener("keydown", h); return () => window.removeEventListener("keydown", h); }, [open, onCancel]);
  if (!open) return null;
  return <div className="scrim center" onClick={onCancel}><div className={"modal card pad" + (wide ? " roomy" : "")} onClick={(e) => e.stopPropagation()} role="alertdialog" aria-label={title}>
    <b className="mtitle">{title}</b><div className="mbody dim">{body}</div>{aside}<div className="acts"><Btn onClick={onCancel}>Cancel</Btn><Btn danger={!safe} primary={safe} disabled={blocked} onClick={onConfirm}>{confirm}</Btn></div></div></div>;
}

/** How a removal happens. Deleting for good comes first and is what every dialog starts on. */
export function HowToRemove({ permanent, onChange, children }: { permanent: boolean; onChange: (v: boolean) => void; children?: ReactNode }) {
  const name = useId();
  return <fieldset className="rm-how">
    <legend className="sr">What happens to these</legend>
    <label className={permanent ? "on danger" : ""}><input type="radio" name={name} checked={permanent} onChange={() => onChange(true)} /><span><b>Delete permanently</b><small>Frees the space now. There is no undo.</small></span></label>
    <label className={permanent ? "" : "on"}><input type="radio" name={name} checked={!permanent} onChange={() => onChange(false)} /><span><b>Move to the Trash</b><small>You can put things back. Space returns when you empty the Trash.</small></span></label>
    {children}
  </fieldset>;
}

/** While a removal runs: files drop into the Trash. No percentage, because the work does not report one. */
export function Moving({ title, note }: { title: string; note: string }) {
  return (
    <div className="moving" role="status" aria-live="polite">
      <div className="moving-art" aria-hidden="true"><i /><i /><i /><Ico name="trash" size={44} /></div>
      <b>{title}</b><span className="dim">{note}</span>
    </div>
  );
}
export const DoneMark = ({ size = 48 }: { size?: number }) =>
  <svg className="done-check" style={{ width: size, height: size }} viewBox="0 0 48 48" aria-hidden="true"><circle cx="24" cy="24" r="21" pathLength="1" /><path d="M15 25l6 6 12-13" pathLength="1" /></svg>;

export const SampleBanner = () => <div className="sample">Sample data. Run the app with <code>pnpm tauri dev</code> to read this Mac.</div>;
export const Empty = ({ title, children }: { title: string; children?: ReactNode }) => <Card pad><b>{title}</b>{children && <p className="dim">{children}</p>}</Card>;

/** Load once, reload on `deps`, optional polling. Returns {data, sample, error, loading, reload}. */
export function useLoad<T>(load: () => Promise<{ data: T; sample: boolean }>, deps: unknown[] = [], pollMs?: number) {
  const [s, set] = useState<{ data: T | null; sample: boolean; error: string | null; loading: boolean }>({ data: null, sample: false, error: null, loading: true });
  const [n, setN] = useState(0);
  const asked = useRef(false); // true when the person pressed a button, so the reading state stays long enough to be seen
  const shown = useRef<string | null>(null); // which reading is on screen
  useEffect(() => {
    let live = true, busy = false;
    const hold = asked.current ? 700 : 0; asked.current = false;
    set((p) => (p.loading ? p : { ...p, loading: true })); // polls below do not set this, so they stay quiet
    const run = (ms = 0, poll = false) => {
      if (poll && busy) return; // a poll never queues up behind a slow read
      busy = true;
      const [work, key] = read(load, ms > 0);
      // Something not on screen yet that was read before shows at once; the fresh reading replaces it.
      const old = !poll && key && key !== shown.current ? remembered<{ data: T; sample: boolean }>(key) : undefined;
      if (old) { shown.current = key; set({ data: old.data, sample: old.sample, error: null, loading: true }); }
      atLeast(ms, work)
        .then((r) => { if (!live) return; shown.current = key; set({ data: r.data, sample: r.sample, error: null, loading: false }); })
        .catch((e) => live && set((p) => ({ ...p, error: String(e), loading: false })))
        .finally(() => { busy = false; });
    };
    run(hold); const t = pollMs ? setInterval(() => run(0, true), pollMs) : undefined;
    return () => { live = false; if (t) clearInterval(t); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [...deps, n]);
  return { ...s, reload: () => { asked.current = true; setN((x) => x + 1); } };
}

/** Standard wrapper: header + loading/error/sample handling around a page body. */
export function Page<T>({ title, subtitle, actions, state, children }: { title: string; subtitle?: string; actions?: ReactNode; state: { data: T | null; sample: boolean; error: string | null; loading: boolean }; children: (d: T) => ReactNode }) {
  return <div className="page"><PageHead title={title} subtitle={subtitle} actions={actions} />
    {state.sample && <SampleBanner />}
    {state.loading && state.data !== null && <div className="sweep" role="status" aria-label="Reading again" />}
    {state.error ? <Empty title="Could not read this Mac">{state.error}</Empty> : state.loading && !state.data ? <Loading /> : state.data ? children(state.data) : null}</div>;
}
