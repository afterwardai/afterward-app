import type { ReactNode } from "react";
import { Bar } from "../../kit";
import { signed } from "./fmt";
import { AgentLink } from "../../links";

/** Categorical colors for series (agents, model families). The cobalt action color leads; the rest stay muted. */
export const SERIES = ["var(--c1)", "var(--c2)", "var(--c3)", "var(--c4)", "var(--c5)", "var(--c6)", "var(--c7)", "var(--c8)", "var(--c9)"];
export const AGENT_ORDER = ["claude", "codex", "pi", "opencode", "goose", "cursor", "grok", "gemini", "aider"];
export const agentColor = (id: string) => SERIES[Math.max(0, AGENT_ORDER.indexOf(id)) % SERIES.length];
const FAMILIES = ["Opus", "Sonnet", "Haiku", "GPT-5", "Gemini Pro", "Pi", "Unknown"];
export const familyColor = (name: string) => { const i = FAMILIES.indexOf(name); return i >= 0 ? SERIES[i] : "var(--c-other)"; };

export interface Series { id: string; label: string; color: string }

export function Legend({ items }: { items: Series[] }) {
  return <ul className="in-legend">{items.map((s) => <li key={s.id}><i style={{ background: s.color }} /><AgentLink name={s.label} size={12} /></li>)}</ul>;
}

/** Vertical stacked bars, one per slot. `values[i]` holds one number per series, in the order of `series`. */
export function StackedBars({ values, labels, series, height = 140, format, label, mark }: { values: number[][]; labels: string[]; series: Series[]; height?: number; format: (n: number) => string; label: string; /** A level to compare the bars with, such as a limit. */ mark?: number }) {
  const W = 600, H = height, pad = 4, top = Math.max(...values.map((v) => v.reduce((a, b) => a + b, 0)), mark ?? 0, 1e-9);
  const n = Math.max(values.length, 1), slot = W / n, bw = Math.max(2, Math.min(slot * 0.68, 36));
  return (
    <div className="in-chart">
      <span className="in-ymax faint">{format(top)}</span>
      <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" role="img" aria-label={label} style={{ height }}>
        <line x1="0" x2={W} y1={H - 0.5} y2={H - 0.5} className="in-axis" />
        <line x1="0" x2={W} y1={pad} y2={pad} className="in-grid" />
        {values.map((v, i) => {
          let y = H; const x = i * slot + (slot - bw) / 2;
          return <g key={i}><title>{`${labels[i]}: ${format(v.reduce((a, b) => a + b, 0))}`}</title>
            {v.map((x1, k) => { const h = (x1 / top) * (H - pad); y -= h; return h > 0.3 ? <rect key={k} x={x} y={y} width={bw} height={h} rx="1.5" fill={series[k]?.color ?? "var(--c-other)"} /> : null; })}</g>;
        })}
        {mark ? <line className="in-mark" x1="0" x2={W} y1={H - (mark / top) * (H - pad)} y2={H - (mark / top) * (H - pad)}><title>{`Limit ${format(mark)}`}</title></line> : null}
      </svg>
      <div className="in-xaxis faint"><span>{labels[0]}</span><span>{labels[labels.length - 1]}</span></div>
    </div>
  );
}

/** A count histogram. Bars are cobalt; the bucket label sits under each bar. */
export function Histogram({ buckets, label, unit = "" }: { buckets: { label: string; count: number }[]; label: string; unit?: string }) {
  const top = Math.max(...buckets.map((b) => b.count), 1);
  return (
    <div className="in-hist" role="img" aria-label={label}>
      {buckets.map((b) => (
        <div key={b.label} className="in-hcol" title={`${b.label}: ${b.count}${unit}`}>
          <span className="in-hn faint">{b.count}</span>
          <i style={{ height: `${Math.max(b.count > 0 ? 3 : 0, (b.count / top) * 100)}%` }} />
          <span className="in-hl faint">{b.label}</span>
        </div>
      ))}
    </div>
  );
}

/** One or more lines on a shared 0..1 scale (or `max`), in series colors. */
export function LineChart({ lines, height = 170, label, yLabel }: { lines: { id: string; values: number[]; color: string }[]; height?: number; label: string; yLabel?: [string, string] }) {
  const W = 600, H = height, n = Math.max(...lines.map((l) => l.values.length), 2), top = Math.max(...lines.flatMap((l) => l.values), 1e-9);
  return (
    <div className="in-chart">
      {yLabel && <span className="in-ymax faint">{yLabel[1]}</span>}
      <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" role="img" aria-label={label} style={{ height }}>
        <line x1="0" x2={W} y1={H - 0.5} y2={H - 0.5} className="in-axis" />
        <line x1="0" x2={W} y1={4} y2={4} className="in-grid" />
        {lines.map((l) => (
          <path key={l.id} fill="none" stroke={l.color} strokeWidth="1.8" strokeLinejoin="round" vectorEffect="non-scaling-stroke"
            d={l.values.map((v, i) => `${i === 0 ? "M" : "L"}${(i / (n - 1)) * W},${H - 2 - (v / top) * (H - 8)}`).join(" ")} />
        ))}
      </svg>
      {yLabel && <div className="in-xaxis faint"><span>{yLabel[0]}</span></div>}
    </div>
  );
}

/** A labelled horizontal bar: name on the left, value on the right, bar underneath. */
export function HBar({ label, value, fraction, color, sub, title }: { label: ReactNode; value: ReactNode; fraction: number; color?: string; sub?: ReactNode; title?: string }) {
  return (
    <div className="in-hbar" title={title}>
      <div className="in-hrow"><span className="in-hlabel">{label}</span><span className="mono">{value}</span></div>
      <span className="in-track"><i style={{ width: `${Math.max(1.5, Math.min(100, fraction * 100))}%`, background: color ?? "var(--primary)" }} /></span>
      {sub && <small className="faint">{sub}</small>}
    </div>
  );
}

/** A change against the period before. Green and red only say better or worse; grey is neutral. */
export function Delta({ change, good }: { change: number | null; good: boolean | null }) {
  if (change === null) return <span className="faint">–</span>;
  return <span className={`in-delta ${good === null ? "" : good ? "good" : "bad"}`} title="Against the period before">{change === 0 ? "0%" : signed(change)}</span>;
}

/** A segmented bar made of consecutive shares, for "where the time goes" and "where the money goes". */
export function Split({ parts, label }: { parts: { id: string; share: number; color: string }[]; label: string }) {
  return <div className="in-split" role="img" aria-label={label}>{parts.map((p) => <i key={p.id} style={{ width: `${Math.max(p.share * 100, p.share > 0 ? 0.8 : 0)}%`, background: p.color }} />)}</div>;
}

export const Meter = ({ value, label }: { value: number; label: string }) => <div role="meter" aria-label={label} aria-valuenow={Math.round(value * 100)} aria-valuemin={0} aria-valuemax={100}><Bar value={value} tone={value >= 0.9 ? "red" : value >= 0.7 ? "amber" : undefined} /></div>;
