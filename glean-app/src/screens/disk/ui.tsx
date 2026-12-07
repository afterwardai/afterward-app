import { useEffect, useState, type ReactNode } from "react";
import { call } from "../../api";

/** A real switch (role=switch), keyboard reachable. */
export function Switch({ on, onChange, label, disabled }: { on: boolean; onChange: (v: boolean) => void; label: string; disabled?: boolean }) {
  return <button role="switch" aria-checked={on} aria-label={label} disabled={disabled} className={`sw ${on ? "on" : ""}`} onClick={(e) => { e.stopPropagation(); onChange(!on); }}><i /></button>;
}

export function Check({ on, onChange, label, disabled, indeterminate }: { on: boolean; onChange: (v: boolean) => void; label: string; disabled?: boolean; indeterminate?: boolean }) {
  return <input type="checkbox" className="ck" checked={on} aria-label={label} disabled={disabled} ref={(el) => { if (el) el.indeterminate = !!indeterminate && !on; }} onClick={(e) => e.stopPropagation()} onChange={(e) => onChange(e.target.checked)} />;
}

export function Pick<T extends string | number>({ value, options, onChange, label, fmt }: { value: T; options: T[]; onChange: (v: T) => void; label: string; fmt?: (v: T) => string }) {
  return <select className="pick" aria-label={label} value={String(value)} onChange={(e) => onChange((typeof value === "number" ? Number(e.target.value) : e.target.value) as T)}>{options.map((o) => <option key={String(o)} value={String(o)}>{fmt ? fmt(o) : String(o)}</option>)}</select>;
}

/** Tier chip: the trust ladder in words, never colour alone. */
export function TierTag({ tier }: { tier: "rebuildable" | "on_remote" | "only_here" }) {
  const t = { rebuildable: ["Rebuildable", "green"], on_remote: ["On a remote", "blue"], only_here: ["Only here", "amber"] } as const;
  return <span className={`tag ${t[tier][1]}`}>{t[tier][0]}</span>;
}

/** Runs a Rust method, tracking busy and error. In a plain browser the sample is returned. */
export function useAction() {
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  async function act<T>(key: string, module: string, method: string, args: unknown, sample: () => T): Promise<T | null> {
    setBusy(key); setError(null);
    try { return (await call<T>(module, method, args, sample)).data; }
    catch (e) { setError(String(e)); return null; }
    finally { setBusy(null); }
  }
  return { busy, error, setError, act };
}

export const Notice = ({ children, tone }: { children: ReactNode; tone?: "warn" | "ok" }) => <div className={`notice ${tone ?? ""}`} role="status">{children}</div>;

export function useTick(ms: number) { const [n, setN] = useState(0); useEffect(() => { const t = setInterval(() => setN((x) => x + 1), ms); return () => clearInterval(t); }, [ms]); return n; }
export const dgo = "disk";
export const homeShort = (p: string) => p;
