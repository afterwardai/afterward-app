import { useEffect, useState, type ReactNode } from "react";
import { Btn } from "../../kit";

export function useDebounced<T>(v: T, ms = 300): T {
  const [d, set] = useState(v);
  useEffect(() => { const t = setTimeout(() => set(v), ms); return () => clearTimeout(t); }, [v, ms]);
  return d;
}

export function SearchBox({ value, onChange, placeholder, busy, width = 280 }: { value: string; onChange: (v: string) => void; placeholder: string; busy?: boolean; width?: number }) {
  return (
    <label className="tr-search" style={{ maxWidth: width }}>
      <svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="7" cy="7" r="4.5" /><path d="M10.5 10.5L14 14" /></svg>
      <input value={value} onChange={(e) => onChange(e.target.value)} placeholder={placeholder} aria-label={placeholder} />
      {busy ? <i className="tr-busy" aria-label="Searching" /> : value ? <button type="button" aria-label="Clear search" onClick={() => onChange("")}>×</button> : null}
    </label>
  );
}

export function Sel<T extends string | number>({ value, onChange, options, label }: { value: T; onChange: (v: T) => void; options: { id: T; label: string }[]; label: string }) {
  return (
    <select className="tr-sel" aria-label={label} value={String(value)} onChange={(e) => { const o = options.find((x) => String(x.id) === e.target.value); if (o) onChange(o.id) }}>
      {options.map((o) => <option key={String(o.id)} value={String(o.id)}>{o.label}</option>)}
    </select>
  );
}

export const KV = ({ k, v, warn }: { k: string; v: ReactNode; warn?: boolean }) =>
  <div className="tr-kv"><span className="dim">{k}</span><span className={warn ? "warn" : ""}>{v}</span></div>;

export const Code = ({ text, bad, tall }: { text: string; bad?: boolean; tall?: boolean }) =>
  <pre className={"tr-code" + (bad ? " bad" : "") + (tall ? " tall" : "")} tabIndex={0}>{text || "(nothing)"}</pre>;

/** Pretty JSON you can fold, for the raw record of a span or turn. */
export function JsonTree({ value, name, depth = 0 }: { value: unknown; name?: string; depth?: number }) {
  const key = name !== undefined ? <span className="jk">{name}: </span> : null;
  if (value === null || typeof value !== "object") {
    const cls = typeof value === "string" ? "js" : typeof value === "number" ? "jn" : "jb";
    return <div className="jrow">{key}<span className={cls}>{typeof value === "string" ? JSON.stringify(value) : String(value)}</span></div>;
  }
  const entries = Array.isArray(value) ? value.map((v, i) => [String(i), v] as const) : Object.entries(value as Record<string, unknown>);
  const open = Array.isArray(value) ? "[" : "{", close = Array.isArray(value) ? "]" : "}";
  if (!entries.length) return <div className="jrow">{key}<span className="dim">{open}{close}</span></div>;
  return (
    <details open={depth < 2} className="jtree">
      <summary>{key}<span className="dim">{open}{!depth ? "" : ` ${entries.length}`}</span></summary>
      <div className="jkids">{entries.map(([k, v]) => <JsonTree key={k} name={k} value={v} depth={depth + 1} />)}</div>
      <div className="dim">{close}</div>
    </details>
  );
}

export function Modal({ title, onClose, children, wide }: { title: string; onClose: () => void; children: ReactNode; wide?: boolean }) {
  useEffect(() => { const h = (e: KeyboardEvent) => e.key === "Escape" && onClose(); window.addEventListener("keydown", h); return () => window.removeEventListener("keydown", h); }, [onClose]);
  return (
    <div className="scrim center" style={{ zIndex: 30 }} onClick={onClose}>
      <div className={"modal card pad tr-modal" + (wide ? " wide" : "")} role="dialog" aria-label={title} onClick={(e) => e.stopPropagation()}>
        <div className="tr-modal-h"><b>{title}</b><Btn onClick={onClose}>Close</Btn></div>
        {children}
      </div>
    </div>
  );
}

/** A thin bar for a share of something, in neutral ink unless it is a failure. */
export const Meter = ({ value, bad }: { value: number; bad?: boolean }) =>
  <span className={"tr-meter" + (bad ? " bad" : "")}><i style={{ width: `${Math.max(2, Math.min(100, value * 100))}%` }} /></span>;

export const Toast = ({ text }: { text: string | null }) => text ? <div className="tr-toast" role="status">{text}</div> : null;
