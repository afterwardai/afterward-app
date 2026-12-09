// A small squarified treemap in SVG. Area is size on disk; shades of the one ink colour tell neighbours apart.
export interface Tile { id: string; label: string; bytes: number; sub?: string }
interface Rect { x: number; y: number; w: number; h: number }

function worst(row: number[], side: number) {
  const s = row.reduce((a, b) => a + b, 0), max = Math.max(...row), min = Math.min(...row);
  return Math.max((side * side * max) / (s * s), (s * s) / (side * side * min));
}

export function layout(tiles: Tile[], W: number, H: number): (Tile & Rect)[] {
  const items = tiles.filter((t) => t.bytes > 0).sort((a, b) => b.bytes - a.bytes);
  const total = items.reduce((a, t) => a + t.bytes, 0);
  if (!total) return [];
  const scale = (W * H) / total;
  const out: (Tile & Rect)[] = [];
  let { x, y, w, h } = { x: 0, y: 0, w: W, h: H };
  let i = 0;
  while (i < items.length) {
    const side = Math.min(w, h);
    let row: number[] = [], j = i;
    while (j < items.length) {
      const next = [...row, items[j].bytes * scale];
      if (row.length && worst(next, side) > worst(row, side)) break;
      row = next; j++;
    }
    const sum = row.reduce((a, b) => a + b, 0);
    const thick = sum / side;
    let off = 0;
    for (let k = i; k < j; k++) {
      const len = (items[k].bytes * scale) / thick;
      out.push(w >= h ? { ...items[k], x, y: y + off, w: thick, h: len } : { ...items[k], x: x + off, y, w: len, h: thick });
      off += len;
    }
    if (w >= h) { x += thick; w -= thick; } else { y += thick; h -= thick; }
    i = j;
  }
  return out;
}

export function Treemap({ tiles, onPick, fmt, label }: { tiles: Tile[]; onPick?: (id: string) => void; fmt: (n: number) => string; label: string }) {
  const W = 1000, H = 300;
  const rects = layout(tiles, W, H);
  return <svg className="lib-tree" viewBox={`0 0 ${W} ${H}`} role="group" aria-label={label}>
    {rects.map((r, n) => {
      const big = r.w > 110 && r.h > 46;
      return <g key={r.id} tabIndex={onPick ? 0 : undefined} role={onPick ? "button" : undefined} aria-label={`${r.label}, ${fmt(r.bytes)}`}
        onClick={() => onPick?.(r.id)} onKeyDown={(e) => { if (onPick && (e.key === "Enter" || e.key === " ")) { e.preventDefault(); onPick(r.id); } }}>
        <rect x={r.x + 1} y={r.y + 1} width={Math.max(r.w - 2, 0)} height={Math.max(r.h - 2, 0)} rx={4} fill="currentColor" opacity={0.1 + 0.07 * (n % 4)} />
        {big && <text x={r.x + 10} y={r.y + 22} className="lib-tree-t">{r.label.length > r.w / 9 ? r.label.slice(0, Math.floor(r.w / 9) - 1) + "…" : r.label}</text>}
        {big && <text x={r.x + 10} y={r.y + 40} className="lib-tree-s">{fmt(r.bytes)}</text>}
        <title>{`${r.label} · ${fmt(r.bytes)}`}</title>
      </g>;
    })}
  </svg>;
}
