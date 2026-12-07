// Number and time formatting for Insights, on the same locale rules as ../../format.ts.
const nf = (max: number, min = 0) => new Intl.NumberFormat(undefined, { maximumFractionDigits: max, minimumFractionDigits: min });
export const num = (n: number) => nf(0).format(n);
export const money = (v: number) => (v >= 1000 ? `$${nf(1).format(v / 1000)}K` : `$${nf(2, 2).format(v)}`);
export const money0 = (v: number) => `$${nf(0).format(v)}`;
export const pct = (ratio: number) => `${nf(1).format(ratio * 100)}%`;
export const pct0 = (v: number) => `${nf(0).format(v)}%`;
/** 45 s, 12 min, 1.4 hr */
export function dur(s: number): string {
  if (!(s > 0)) return "0 s";
  if (s >= 3600) return `${nf(1).format(s / 3600)} hr`;
  if (s >= 90) return `${nf(0).format(s / 60)} min`;
  return `${nf(0).format(s)} s`;
}
export const rate = (bps: number) => {
  const u = ["B/s", "KB/s", "MB/s", "GB/s"]; let i = 0, v = bps;
  while (v >= 1000 && i < u.length - 1) { v /= 1000; i++; }
  return `${nf(v >= 100 || i === 0 ? 0 : 1).format(v)} ${u[i]}`;
};
/** RAM is quoted in binary gigabytes, like the "24 GB" on the box. */
export const mem = (b: number) => (b >= 1 << 30 ? `${nf(1).format(b / 2 ** 30)} GB` : `${nf(0).format(b / 2 ** 20)} MB`);
export const shortDate = (iso: string) => new Date(`${iso}T12:00:00`).toLocaleDateString(undefined, { month: "short", day: "numeric" });
export const weekday = (iso: string) => new Date(`${iso}T12:00:00`).toLocaleDateString(undefined, { weekday: "short" });
export const plural = (n: number, one: string, many = `${one}s`) => `${num(n)} ${n === 1 ? one : many}`;
/** "−14%" for a change that is already a whole percent. */
export const signed = (c: number) => `${c > 0 ? "+" : c < 0 ? "−" : ""}${num(Math.abs(c))}%`;
export const uptime = (s: number) => { const d = Math.floor(s / 86400), h = Math.floor((s % 86400) / 3600); return `up ${d > 0 ? `${d}d ` : ""}${h}h`; };
