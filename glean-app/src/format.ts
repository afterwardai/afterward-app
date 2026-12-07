// One formatter for every number, following the system locale.
const nf = (max: number) => new Intl.NumberFormat(undefined, { maximumFractionDigits: max });
export function bytes(n: number): string {
  const u = ["B", "KB", "MB", "GB", "TB"]; let i = 0; let v = n;
  while (v >= 1000 && i < u.length - 1) { v /= 1000; i++; }
  return `${nf(v >= 100 || i < 2 ? 0 : 2).format(v)} ${u[i]}`;
}
export function tokens(n: number): string {
  if (n >= 1e9) return `${nf(1).format(n / 1e9)}B`;
  if (n >= 1e6) return `${nf(1).format(n / 1e6)}M`;
  if (n >= 1e3) return `${nf(0).format(n / 1e3)}K`;
  return nf(0).format(n);
}
export const percent = (a: number, b: number) => (b > 0 ? Math.round((a / b) * 100) : 0);
export function ago(iso: string): string {
  const m = Math.max(0, Math.round((Date.now() - new Date(iso).getTime()) / 60_000));
  if (m < 1) return "just now"; if (m < 60) return `${m} min ago`;
  const h = Math.round(m / 60); return h < 24 ? `${h} h ago` : `${Math.round(h / 24)} d ago`;
}
