// What keeps going wrong, one row for each problem however often it happened.
import { useEffect, useRef, useState } from "react";
import { Btn, Card, Page, Seg, Tag, useLoad } from "../../kit";
import { ago } from "../../format";
import { copy, dateTimeSec, int } from "./fmt";
import { tr } from "./api";
import { sampleLogs } from "./sample";
import { SearchBox, Sel, useDebounced } from "./parts";
import { ProjectLink, SessionLink, useParam } from "../../links";
import type { LogGroup, Logs } from "./types";

const LEVELS = [{ id: "all", label: "All" }, { id: "error", label: "Errors" }, { id: "warn", label: "Declined" }, { id: "info", label: "Notes" }];
const RANGES = [{ id: "1", label: "24 hours" }, { id: "7", label: "7 days" }, { id: "30", label: "30 days" }];
const SORTS = [{ id: "count", label: "Most often" }, { id: "recent", label: "Most recent" }];
const HIDDEN = "afterward.logs.hidden";

const readHidden = (): string[] => { try { return JSON.parse(localStorage.getItem(HIDDEN) ?? "[]"); } catch { return []; } };

function useHidden() {
  const [list, set] = useState(readHidden);
  const save = (next: string[]) => { set(next); try { localStorage.setItem(HIDDEN, JSON.stringify(next)); } catch { /* private window */ } };
  return { list, hide: (k: string) => save([...list, k]), show: (k: string) => save(list.filter((x) => x !== k)) };
}

/** What to paste into an agent so it deals with the cause. */
function brief(g: LogGroup, days: number): string {
  const one = g.recent[0];
  return [
    `This keeps happening in my agent sessions: ${g.title} (${g.count} times in ${days === 1 ? "24 hours" : `${days} days`}${g.projects.length ? `, in ${g.projects.slice(0, 3).join(", ")}` : ""}).`,
    one?.tool ? `Latest ${one.tool} call: ${one.message.replace(/^.*?(failed|declined [^:]+): /, "")}` : "",
    g.why ? `Error: ${g.why}` : "",
    "Find the cause and fix it. If it is a mistake agents repeat, add one short rule to CLAUDE.md that prevents it.",
  ].filter(Boolean).join("\n");
}

export function LogsPage() {
  const [level, setLevel] = useState("error");
  const [days, setDays] = useState("7");
  const [sort, setSort] = useState("count");
  const [query, setQuery] = useState("");
  const [project, setProject] = useState<string>("");
  const [open, setOpen] = useParam("problem");
  // Search links here with reveal=1: widen the filters so the problem it found is listed, then scroll to it.
  const [reveal, setReveal] = useParam("reveal");
  const [shown, setShown] = useState<string | null>(null);
  useEffect(() => {
    if (reveal !== "1") return;
    setLevel("all"); setDays("30"); setQuery(""); setProject(""); setShowHidden(false); setShown(open); setReveal(null);
  }, [reveal, open, setReveal]);
  const [showHidden, setShowHidden] = useState(false);
  const hidden = useHidden();
  const q = useDebounced(query, 300);
  const state = useLoad(() => tr<Logs>("logs", { level, query: q, project, days: +days, sort }, () => sampleLogs(level, q, project, +days, sort)), [level, q, project, days, sort], 20_000);
  return (
    <Page title="Logs" subtitle="What keeps failing across your agent sessions" state={state}
      actions={<Seg value={days} onChange={setDays} options={RANGES} />}>
      {(l) => {
        const peak = Math.max(...l.slots.map((s) => s[0] + s[1]), 1);
        const groups = l.groups.filter((g) => hidden.list.includes(g.key) === showHidden);
        const muted = l.groups.filter((g) => hidden.list.includes(g.key)).length;
        const span = l.days === 1 ? "24 hours" : `${l.days} days`;
        return (
          <>
            <Card pad>
              <div className="tr-activity-h"><span><b>{int(l.shown)}</b> <span className="dim">events in the last {span}, from {int(l.found)} {l.found === 1 ? "problem" : "different problems"}</span></span>
                <span className="tr-legend"><span><i className="ag0" />Errors</span><span><i className="ag2" />Declined and notes</span></span></div>
              <div className="tr-chart"><div className="tr-bars slim" role="img" aria-label={`${l.shown} events over the last ${span}`}>
                {l.slots.map(([e, o], i) => <span key={i} className="tr-col static" title={`${e} errors, ${o} other`}>
                  {o > 0 && <i className="ag2" style={{ height: `${Math.max(4, (o / peak) * 100)}%` }} />}{e > 0 && <i className="ag0" style={{ height: `${Math.max(4, (e / peak) * 100)}%` }} />}</span>)}
              </div><div className="tr-axis faint"><span>{span} ago</span><span>Now</span></div></div>
            </Card>
            <div className="tr-filters wrap">
              <SearchBox value={query} onChange={setQuery} placeholder="Search commands, errors or projects" busy={query !== q} width={300} />
              <Seg value={level} onChange={setLevel} options={LEVELS} />
              <Sel label="Project" value={project} onChange={setProject} options={[{ id: "", label: "All projects" }, ...l.projects.map((p) => ({ id: p, label: p }))]} />
              <span className="grow" />
              <Sel label="Order" value={sort} onChange={setSort} options={SORTS} />
            </div>
            <Card>
              {groups.length === 0 && <p className="empty tr-pad">{showHidden ? "Nothing hidden in this view." : l.total === 0 ? `Nothing went wrong in the last ${span}.` : "Nothing matches. Clear the search or choose All."}</p>}
              {groups.map((g) => (
                <Problem key={g.key} g={g} days={l.days} open={open === g.key} reveal={shown === g.key} onRevealed={() => setShown(null)} onToggle={() => setOpen(open === g.key ? null : g.key)}
                  hidden={showHidden} onHide={() => (showHidden ? hidden.show(g.key) : hidden.hide(g.key))} />
              ))}
            </Card>
            {(muted > 0 || showHidden) && <div><Btn onClick={() => setShowHidden(!showHidden)}>{showHidden ? "Back to problems" : `Show ${muted} hidden`}</Btn></div>}
            {l.found > l.groups.length && <p className="faint">Showing the first {l.groups.length} of {int(l.found)}. Search or choose a project to narrow them.</p>}
          </>
        );
      }}
    </Page>
  );
}

function Problem({ g, days, open, reveal, onRevealed, onToggle, hidden, onHide }: { g: LogGroup; days: number; open: boolean; reveal: boolean; onRevealed: () => void; onToggle: () => void; hidden: boolean; onHide: () => void }) {
  const [copied, setCopied] = useState(false);
  const el = useRef<HTMLDivElement>(null);
  useEffect(() => { if (reveal) { el.current?.scrollIntoView({ block: "center" }); el.current?.querySelector<HTMLElement>(".lg-head")?.focus(); onRevealed(); } }, [reveal, onRevealed]);
  return (
    <div className={"lg" + (open ? " open" : "")} ref={el}>
      <button type="button" className="lg-head" aria-expanded={open} onClick={onToggle}>
        <span className="lg-count">{int(g.count)}<small className="faint">{g.count === 1 ? "time" : "times"}</small></span>
        <span className="lg-main">
          <b>{g.title}</b>
          <small className={g.why ? "lg-why" : "faint"}>{g.why || g.recent[0]?.message}</small>
        </span>
        <Tag tone={g.level === "error" ? "red" : g.level === "warn" ? "amber" : undefined}>{g.level === "error" ? "Error" : g.level === "warn" ? "Declined" : "Note"}</Tag>
        <span className="lg-where dim">{g.projects[0] ?? ""}{g.projects.length > 1 && <span className="faint"> +{g.projects.length - 1}</span>}</span>
        <span className="lg-when faint">{ago(g.last)}</span>
        <svg viewBox="0 0 16 16" aria-hidden="true" className="lg-caret"><path d="M6 3.5L10.5 8L6 12.5" /></svg>
      </button>
      {open && (
        <div className="lg-body">
          <div className="lg-tools">
            <Btn onClick={() => { copy(brief(g, days)); setCopied(true); setTimeout(() => setCopied(false), 1800); }}>{copied ? "Copied" : "Copy as a task for an agent"}</Btn>
            <Btn onClick={onHide}>{hidden ? "Stop hiding" : "Hide this problem"}</Btn>
            <span className="faint">{g.sessions} {g.sessions === 1 ? "session" : "sessions"}, first seen {ago(g.first)}</span>
          </div>
          {g.why && <pre className="tr-code bad">{g.why}</pre>}
          <ul className="lg-list">
            {g.recent.map((x) => (
              <li key={x.id}>
                <span className="faint">{dateTimeSec(x.at)}</span>
                <span className="lg-cmd"><code>{x.message}</code><small><SessionLink file={x.file}>{x.session || "Open this trace"}</SessionLink></small></span>
                <span className="dim"><ProjectLink name={x.project} /></span>
              </li>
            ))}
          </ul>
          {g.count > g.recent.length && <p className="faint">The latest {g.recent.length} of {int(g.count)}.</p>}
        </div>
      )}
    </div>
  );
}
