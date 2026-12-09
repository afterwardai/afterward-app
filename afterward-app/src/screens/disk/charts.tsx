import { useMemo, useState } from "react";
import { bytes } from "../../format";
import type { MapNode, Sample } from "./types";

// ---- Treemap: squarified, laid out in percentages so it scales with its container ----------------------------------

interface Rect { x: number; y: number; w: number; h: number; node: MapNode }

export function squarify(nodes: MapNode[], x: number, y: number, w: number, h: number): Rect[] {
  const list = nodes.filter((n) => n.bytes > 0).sort((a, b) => b.bytes - a.bytes);
  const total = list.reduce((a, n) => a + n.bytes, 0);
  const out: Rect[] = [];
  if (!total || w <= 0 || h <= 0) return out;
  const scale = (w * h) / total;
  let rest = list.map((n) => ({ n, area: n.bytes * scale }));
  let [cx, cy, cw, ch] = [x, y, w, h];
  const worst = (row: { area: number }[], side: number) => {
    const s = row.reduce((a, r) => a + r.area, 0), mx = Math.max(...row.map((r) => r.area)), mn = Math.min(...row.map((r) => r.area));
    return Math.max((side * side * mx) / (s * s), (s * s) / (side * side * mn));
  };
  while (rest.length) {
    const side = Math.min(cw, ch);
    let row = [rest[0]], i = 1;
    while (i < rest.length && worst([...row, rest[i]], side) <= worst(row, side)) { row.push(rest[i]); i++; }
    rest = rest.slice(row.length);
    const s = row.reduce((a, r) => a + r.area, 0);
    if (cw >= ch) { const rw = s / ch; let yy = cy; for (const r of row) { const rh = r.area / rw; out.push({ x: cx, y: yy, w: rw, h: rh, node: r.n }); yy += rh; } cx += rw; cw -= rw; }
    else { const rh = s / cw; let xx = cx; for (const r of row) { const rw = r.area / rh; out.push({ x: xx, y: cy, w: rw, h: rh, node: r.n }); xx += rw; } cy += rh; ch -= rh; }
  }
  return out;
}

/** One level of the home folder at a time. Click a tile to go inside, the path above to come back. */
export function Treemap({ root, onOpen }: { root: MapNode; onOpen?: (n: MapNode) => void }) {
  const [trail, setTrail] = useState<MapNode[]>([]);
  const cur = trail.length ? trail[trail.length - 1] : root;
  const rects = useMemo(() => squarify(cur.children.length ? cur.children : [cur], 0, 0, 100, 100), [cur]);
  const total = cur.bytes || 1;
  return (
    <div className="tm">
      <nav className="tm-crumbs" aria-label="Folder path">
        {[root, ...trail].map((n, i, a) => <span key={n.path + i}>{i > 0 && <span className="faint"> / </span>}<button className="link" disabled={i === a.length - 1} onClick={() => setTrail(trail.slice(0, i))}>{n.name}</button></span>)}
        <span className="faint"> · {bytes(cur.bytes)}</span>
      </nav>
      <div className="tm-box" role="list" aria-label={`Folders inside ${cur.name}, largest first`}>
        {rects.map((r, i) => {
          const n = r.node, small = n.name === "Smaller items", canOpen = n.children.length > 0;
          const label = `${n.name}, ${bytes(n.bytes)}, ${Math.round((n.bytes / total) * 100)}% of ${cur.name}${n.cleanable ? ", safe to clear" : ""}`;
          return (
            <button key={n.path + n.name + i} role="listitem" className={`tm-tile k${i % 6} ${n.cleanable ? "clean" : ""} ${small ? "small" : ""}`} style={{ left: `${r.x}%`, top: `${r.y}%`, width: `${r.w}%`, height: `${r.h}%` }}
              title={`${label}${n.hint ? `. ${n.hint}` : ""}`} aria-label={label} disabled={small}
              onClick={() => (canOpen ? setTrail([...trail, n]) : onOpen?.(n))}>
              {r.w > 7 && r.h > 9 && <span className="tm-name">{n.name}<small>{bytes(n.bytes)}</small></span>}
            </button>
          );
        })}
      </div>
      <p className="faint tm-note"><i className="tm-key" /> Outlined folders are rebuilt on demand, so they are safe to clear.</p>
    </div>
  );
}

// ---- Free space over time --------------------------------------------------------------------------------------------

export function FreeChart({ samples, floor }: { samples: Sample[]; floor: number }) {
  if (samples.length < 3) return <p className="dim chart-empty">History builds up while the app runs. Keep it open and this fills in.</p>;
  const W = 600, H = 140, P = 4;
  const t0 = samples[0].t, t1 = samples[samples.length - 1].t || t0 + 1;
  const free = samples.map((s) => s.free / 1e9);
  const dmin = Math.min(...free), dmax = Math.max(...free), pad = Math.max((dmax - dmin) * 0.15, 1);
  const lo = dmin - pad, hi = dmax + pad;
  const X = (t: number) => P + ((t - t0) / Math.max(1, t1 - t0)) * (W - 2 * P);
  const Y = (g: number) => H - P - ((g - lo) / Math.max(0.001, hi - lo)) * (H - 2 * P);
  const pts = samples.map((s) => `${X(s.t).toFixed(1)},${Y(s.free / 1e9).toFixed(1)}`);
  const last = samples[samples.length - 1], first = samples[0];
  const delta = last.free - first.free;
  return (
    <figure className="chart" aria-label={`Free space, from ${bytes(first.free)} to ${bytes(last.free)}`}>
      <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" role="img" aria-hidden="true">
        <polygon points={`${P},${H - P} ${pts.join(" ")} ${W - P},${H - P}`} className="area" />
        <polyline points={pts.join(" ")} className="line" vectorEffect="non-scaling-stroke" />
        {floor / 1e9 > lo && floor / 1e9 < hi && <line x1={P} x2={W - P} y1={Y(floor / 1e9)} y2={Y(floor / 1e9)} className="floor" vectorEffect="non-scaling-stroke" />}
      </svg>
      <figcaption className="faint">{bytes(last.free)} free now, {delta === 0 ? "no change" : `${delta > 0 ? "up" : "down"} ${bytes(Math.abs(delta))}`} over this period{floor / 1e9 > lo && floor / 1e9 < hi ? ". Dashed line is your alert floor." : "."}</figcaption>
    </figure>
  );
}

// ---- Contribution grid: one square per day cleaned -------------------------------------------------------------------

export function Contribution({ weeks, days }: { weeks: (string | null)[][]; days: { day: string; bytes: number; runs: number }[] }) {
  const by = new Map(days.map((d) => [d.day, d]));
  const peak = Math.max(1, ...days.map((d) => d.bytes));
  const level = (b: number) => (b <= 0 ? 0 : b / peak > 0.75 ? 4 : b / peak > 0.5 ? 3 : b / peak > 0.2 ? 2 : 1);
  return (
    <div className="contrib" role="img" aria-label={`${days.length} days with a cleanup in the last ${weeks.length} weeks`}>
      {weeks.map((w, i) => <div key={i} className="cw">{w.map((d, j) => d === null ? <i key={j} className="cd none" /> : <i key={j} className={`cd l${level(by.get(d)?.bytes ?? 0)}`} title={`${d}: ${by.get(d) ? bytes(by.get(d)!.bytes) : "nothing cleaned"}`} />)}</div>)}
    </div>
  );
}

/** A stacked bar for parts of a whole. Colours come from the module's category scale. */
export function Stack({ parts, total, label }: { parts: { id: string; bytes: number; cls: string }[]; total: number; label: string }) {
  return <div className="stack" role="img" aria-label={label}>{parts.filter((p) => p.bytes > 0).map((p) => <i key={p.id} className={p.cls} style={{ width: `${(p.bytes / Math.max(total, 1)) * 100}%` }} />)}</div>;
}
