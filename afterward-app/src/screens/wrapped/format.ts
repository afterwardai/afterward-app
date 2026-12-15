export const monthDate = (key: string) => new Date(Number(key.slice(0, 4)), Number(key.slice(5, 7)) - 1, 1);
export const monthName = (key: string) => monthDate(key).toLocaleDateString("en-US", { month: "long", year: "numeric" });
export const shortMonth = (key: string) => monthDate(key).toLocaleDateString("en-US", { month: "long" });
export const dayName = (iso: string) => new Date(`${iso}T00:00:00`).toLocaleDateString("en-US", { day: "numeric", month: "short" });
export const weekday = (iso: string) => new Date(`${iso}T00:00:00`).toLocaleDateString("en-US", { weekday: "long", day: "numeric", month: "short" });
export const num = (n: number) => Math.round(n).toLocaleString("en-US");
export const money = (n: number) => "$" + n.toLocaleString("en-US", { maximumFractionDigits: n >= 100 ? 0 : 2 });
export function duration(s: number): string {
  const m = Math.round(s / 60);
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  return h < 100 ? `${h}h ${m % 60}m` : `${num(h)}h`;
}
export const hourName = (h: number) => `${h % 12 || 12} ${h < 12 ? "am" : "pm"}`;
export const clip = (s: string, n: number) => (s.length > n ? s.slice(0, n - 1).trimEnd() + "…" : s);

/** Breaks text into at most `lines` lines of about `width` characters. */
export function wrapText(text: string, width: number, lines: number): string[] {
  const out: string[] = [];
  let line = "";
  for (const word of text.split(/\s+/).filter(Boolean).flatMap((w) => w.match(new RegExp(`.{1,${width}}`, "g")) ?? [])) {
    if (line && line.length + word.length + 1 > width) { out.push(line); line = word; }
    else line = line ? `${line} ${word}` : word;
  }
  if (line) out.push(line);
  return out.length > lines ? [...out.slice(0, lines - 1), clip(out[lines - 1] + "…", width)] : out;
}
