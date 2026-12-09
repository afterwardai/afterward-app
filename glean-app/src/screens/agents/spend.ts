// Money shown in full, and a limit worth suggesting from what a day usually costs.
const whole = new Intl.NumberFormat(undefined, { maximumFractionDigits: 0 });
const cents = new Intl.NumberFormat(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 });
export const money = (n: number) => `$${(n >= 100 ? whole : cents).format(n)}`;

/** The middle day among the days something was spent. */
export function typicalDay(days: number[]): number {
  const used = days.filter((d) => d > 0).sort((a, b) => a - b);
  if (used.length < 3) return 0;
  const m = Math.floor(used.length / 2);
  return used.length % 2 ? used[m] : (used[m - 1] + used[m]) / 2;
}

/** A quarter above the usual, rounded up to a number a person would type. */
export function suggest(usual: number): number {
  const n = usual * 1.25;
  if (n <= 0) return 0;
  const step = Math.max(5, 10 ** Math.floor(Math.log10(n)) / 2);
  return Math.ceil(n / step) * step;
}
