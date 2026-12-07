// Number and time formatting for the Traces pages. Counts, money and durations all go through Intl, like src/format.ts.
const nf = (max: number, min = 0) => new Intl.NumberFormat(undefined, { maximumFractionDigits: max, minimumFractionDigits: min });
const n0 = nf(0), n1 = nf(1);
export const int = (n: number) => n0.format(Math.round(n));
export const money = (v: number) => (v >= 1000 ? `$${n1.format(v / 1000)}K` : `$${nf(2, 2).format(v)}`);
export function duration(s: number): string {
  if (!isFinite(s) || s <= 0) return "0 s";
  if (s >= 3600) return `${n1.format(s / 3600)} h`;
  if (s >= 90) return `${n0.format(s / 60)} min`;
  if (s >= 1) return `${n0.format(s)} s`;
  return "<1 s";
}
export const msDuration = (ms: number) => (ms >= 1 ? duration(ms / 1000) : "<1 s");
export const pct = (v: number) => `${n0.format(v * 100)}%`;
const time = new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit" });
const stamp = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit", second: "2-digit" });
const stampShort = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
const dayName = new Intl.DateTimeFormat(undefined, { weekday: "long", day: "numeric", month: "short" });
const dayShort = new Intl.DateTimeFormat(undefined, { weekday: "short", month: "short", day: "numeric" });
export const clock = (iso: string) => time.format(new Date(iso));
export const dateTime = (iso: string) => stampShort.format(new Date(iso));
export const dateTimeSec = (iso: string) => stamp.format(new Date(iso));
export const dayShortLabel = (iso: string) => dayShort.format(new Date(iso));
export const startOfDay = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
/** "Today", "Yesterday", or "Sunday, 6 Dec". */
export function dayLabel(iso: string): string {
  const d = startOfDay(new Date(iso)), t = startOfDay(new Date());
  if (d === t) return "Today";
  if (d === t - 86_400_000 || startOfDay(new Date(d + 86_400_000 + 3_600_000)) === t) return "Yesterday";
  return dayName.format(new Date(iso));
}
export const shortPath = (p: string) => p.replace(/^\/Users\/[^/]+/, "~");
export function download(name: string, text: string, type = "text/plain") {
  const url = URL.createObjectURL(new Blob([text], { type }));
  const a = document.createElement("a"); a.href = url; a.download = name; a.click(); URL.revokeObjectURL(url);
}
export const copy = (t: string) => navigator.clipboard?.writeText(t).catch(() => undefined);
