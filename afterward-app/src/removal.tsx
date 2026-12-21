// Watching things leave: one list from the first item to the last, each marked as the core reports it.
// The marks may trail the work, so they can be followed by eye, but they never run ahead of it.
import { type ReactNode, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { refreshActivity, useTask } from "./activity";
import { bytes } from "./format";
import { Ico } from "./icons";
import { DoneMark, useCountUp } from "./kit";

export interface RemovalItem { id: string; name: string; detail: string; bytes: number }
/** What really happened, once the call has returned. `why` holds every item that did not (fully) move. */
export interface RemovalResult { why: Record<string, string>; freed: number }
export interface Skipped { name: string; why: string }
export interface Run { since: number; taskKey: string; items: RemovalItem[]; skipped: Skipped[]; result: RemovalResult | null }

// The latest run of each kind, kept outside the page that started it, so the sidebar can show it from anywhere.
type Kept = { run: Run; trash: boolean };
let runs: Record<string, Kept> = {};
const watchers = new Set<() => void>();
export function keepRun(run: Run, trash: boolean) {
  runs = { ...runs, [run.taskKey]: { run, trash } };
  watchers.forEach((f) => f());
  const { result, items } = run;
  if (result && items.some((i) => !(i.id in result.why))) window.dispatchEvent(new CustomEvent("afterward:cleaned", { detail: result.freed }));
}
export function dropRun(taskKey: string) { const { [taskKey]: _, ...rest } = runs; runs = rest; watchers.forEach((f) => f()); }
const subscribe = (f: () => void) => { watchers.add(f); return () => { watchers.delete(f); }; };
/** The run behind a task, if this window started it. */
export function useKeptRun(taskKey: string, startedMs: number): Kept | null {
  const kept = useSyncExternalStore(subscribe, () => runs[taskKey]);
  return kept && startedMs >= kept.run.since - 1000 ? kept : null;
}

// "going", not "moving" or "now": both classes already style other things.
type State = "waiting" | "going" | "moved" | "failed";

const still = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Walk up to `target` one item at a time. */
function useCursor(target: number, count: number) {
  const [at, setAt] = useState(0);
  useEffect(() => {
    if (at >= target) return;
    if (still()) { setAt(target); return; }
    const t = window.setTimeout(() => setAt(at + 1), Math.max(60, Math.min(160, 1800 / Math.max(1, count))));
    return () => window.clearTimeout(t);
  }, [at, target, count]);
  return at;
}

/** The progress track draws at most this many marks: past it, neighbouring items share one, or a long run would spill out of its row. */
const MARKS = 120;
/** [start, end) index ranges that split `n` items into at most MARKS even groups. */
function segments(n: number): [number, number][] {
  const per = Math.max(1, Math.ceil(n / MARKS)), out: [number, number][] = [];
  for (let a = 0; a < n; a += per) out.push([a, Math.min(n, a + per)]);
  return out;
}

export function Removal({ run, trash = true, children }: { run: Run; trash?: boolean; children?: ReactNode }) {
  const { items, result, since } = run;
  const task = useTask(run.taskKey);
  // An older run of the same kind may still be listed; only this one counts.
  const steps = task && task.started_ms >= since - 1000 ? task.steps : [];
  useEffect(() => {
    if (result) return;
    const t = window.setInterval(() => refreshActivity(), 300);
    return () => window.clearInterval(t);
  }, [result]);

  const okOf = new Map(steps.map((s) => [s.id, s.ok]));
  if (result) for (const i of items) okOf.set(i.id, !(i.id in result.why));
  let known = 0;
  while (known < items.length && okOf.has(items[known].id)) known++;
  const at = useCursor(known, items.length);
  const finished = !!result && at >= items.length;
  const stateOf = (i: number): State => (i < at ? (okOf.get(items[i].id) ? "moved" : "failed") : i === at ? "going" : "waiting");

  const total = items.reduce((a, i) => a + i.bytes, 0);
  const moved = items.reduce((a, i, n) => a + (stateOf(n) === "moved" ? i.bytes : 0), 0);
  const shown = useCountUp(finished ? result.freed : moved, 240);
  const movedCount = items.filter((_, n) => stateOf(n) === "moved").length;
  const failedCount = finished ? items.length - movedCount : 0;
  const went = trash ? "moved to the Trash" : "removed";

  const current = useRef<HTMLLIElement>(null);
  useEffect(() => { current.current?.scrollIntoView({ block: "nearest" }); }, [at]);

  return (
    <div className={"rm" + (finished ? " finished" : "")}>
      <div className="rm-head">
        <div className="rm-sum">
          {finished && movedCount > 0 && <DoneMark size={40} />}
          <div>
            <div><b className="fig">{bytes(shown)}</b> <span className="dim">{finished ? went : `of ${bytes(total)} ${went}`}</span></div>
            <div className="faint" role="status">
              {finished
                ? `${movedCount} of ${items.length} item${items.length === 1 ? "" : "s"}${failedCount ? `, ${failedCount} did not ${trash ? "move" : "go"}` : ""}`
                : `${Math.min(at + 1, items.length)} of ${items.length}: ${items[at]?.name ?? "finishing"}`}
            </div>
          </div>
        </div>
        <div className="rm-track" aria-hidden="true">
          {segments(items.length).map(([a, b]) => {
            const st = Array.from({ length: b - a }, (_, k) => stateOf(a + k));
            const s: State = st.includes("going") ? "going" : st.every((x) => x === "waiting") ? "waiting"
              : st.includes("waiting") ? "going" : st.includes("failed") ? "failed" : "moved";
            const grow = items.slice(a, b).reduce((sum, i) => sum + Math.max(i.bytes, total * 0.008), 0);
            return <i key={a} className={s} style={{ flexGrow: grow }} />;
          })}
        </div>
      </div>

      <ul className="rm-list">
        {items.map((i, n) => {
          const s = stateOf(n);
          return (
            <li key={i.id} className={s} ref={s === "going" ? current : undefined}>
              <span className="rm-mark">
                {s === "moved" ? <DoneMark size={18} /> : s === "failed" ? <Ico name="warn" size={16} /> : <i />}
                <span className="sr">{s === "moved" ? (trash ? "Moved" : "Removed") : s === "failed" ? "Not moved" : s === "going" ? "Moving" : "Waiting"}</span>
              </span>
              <span className="rm-name"><b className="trunc">{i.name}</b>
                <small className="trunc" title={s === "failed" ? result?.why[i.id] : i.detail}>{s === "failed" && result?.why[i.id] ? result.why[i.id] : i.detail}</small></span>
              <span className="num">{i.bytes ? bytes(i.bytes) : ""}</span>
            </li>
          );
        })}
      </ul>

      {run.skipped.length > 0 && (
        <div className="rm-skipped"><b>Left alone ({run.skipped.length})</b>
          <ul>{run.skipped.map((s) => <li key={s.name}>{s.name}: {s.why}</li>)}</ul>
        </div>
      )}
      {finished && children}
    </div>
  );
}
