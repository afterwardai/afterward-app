/** A small smooth line with a soft fill, in neutral ink. Drawn in SVG so it scales with its tile. */
export function Spark({ values, color }: { values: number[]; color: string }) {
  const W = 200, H = 40, hi = Math.max(...values, 1e-9), n = values.length;
  if (n < 2 || hi <= 1e-9) return <div className="spark-gap dotted" />;
  const pts = values.map((v, i) => [(i / (n - 1)) * W, 4 + (H - 8) * (1 - v / hi)] as const);
  const line = pts.map(([x, y], i) => (i === 0 ? `M${x},${y}` : `L${x},${y}`)).join(" ");
  return (
    <svg className="spark" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden="true">
      <path d={`${line} L${W},${H} L0,${H}Z`} fill={color} fillOpacity=".08" />
      <path d={line} fill="none" stroke={color} strokeWidth="1.6" strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
    </svg>
  );
}
