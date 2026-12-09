// The first thing you see of a session: what came out of it, how it went, and what is worth a second look.
import { Btn, Card, CardHead, Tag } from "../../kit";
import { Markdown } from "../../Markdown";
import { tokens } from "../../format";
import { duration, int, money, msDuration, pct } from "./fmt";
import { allSteps, failureGroups, repeats, timeByKey } from "./layout";
import { Meter } from "./parts";
import { Fold } from "./Steps";
import type { Detail } from "./types";

const PR_STATE: Record<string, { label: string; tone?: "green" | "blue" | "amber" }> = { MERGED: { label: "Merged", tone: "green" }, OPEN: { label: "Open", tone: "blue" }, CLOSED: { label: "Closed", tone: "amber" } };
const SHOWN = 5, BARS = 96;
const plural = (n: number, one: string) => `${int(n)} ${one}${n === 1 ? "" : "s"}`;
type Step = ReturnType<typeof allSteps>[number];

export function Summary({ d, jump, open }: { d: Detail; jump: (id: string) => void; open: (url: string) => void }) {
  const b = d.detail, f = d.facts, { prs, commits, pushed } = d.made;
  const all = allSteps(b);
  const last = [...b.turns].reverse().find((t) => t.reply);
  const times = d.usual_cost > 0 ? d.cost / d.usual_cost : 0; // both without helpers
  const added = b.files.reduce((s, x) => s + x.added, 0), removed = b.files.reduce((s, x) => s + x.removed, 0);

  // A command that kept failing is one thing to read: its error, and how often it was run.
  const runs = repeats(b);
  const failures = failureGroups(all.filter((x) => x.span.failed)).map((g) => {
    const target = all.find((x) => x.id === g.id)?.span.target;
    return { ...g, run: runs.find((r) => r.what === target) };
  });
  const circles = runs.filter((r) => !r.failed && r.count >= 5).slice(0, 3);

  const byKey = timeByKey(b).slice(0, 6), top = Math.max(...byKey.map((k) => k.ms), 1);
  const slowest = [...all].sort((a, c) => c.span.ms - a.span.ms).filter((x) => x.span.ms >= 5000).slice(0, 5);

  const figures: { label: string; value: string; note: string; tone?: "warn" | "bad" }[] = [
    { label: "Working time", value: duration(b.seconds), note: `${duration(f.wait_seconds)} waiting on you` },
    { label: "Cost", value: money(b.cost), note: times ? `${times.toFixed(1)}× your usual` : "At list prices", tone: times > 2 ? "warn" : undefined },
    { label: "Steps", value: int(all.length), note: b.failed ? `${int(b.failed)} failed` : "None failed", tone: b.failed ? "bad" : undefined },
    { label: "Peak context", value: tokens(f.peak_context), note: [f.cache_hit_rate === null ? "" : `${pct(f.cache_hit_rate)} from cache`, f.compactions ? `compacted ${f.compactions === 1 ? "once" : `${f.compactions} times`}` : ""].filter(Boolean).join(", ") || "No cache figures", tone: f.peak_context > 150_000 ? "warn" : undefined },
  ];

  return (
    <div className="trm">
      <Card>
        <CardHead title="Where it ended up" right={b.files.length ? <>{plural(b.files.length, "file")} <span className="ok">+{int(added)}</span> <span className="bad">−{int(removed)}</span></> : undefined} />
        <div className="trm-body">
          {prs.map((p) => { const s = PR_STATE[p.state] ?? { label: "State unknown" };
            return <div className="trm-pr" key={p.url}><b>Pull request #{p.number}</b><Tag tone={s.tone}>{s.label}</Tag><Btn onClick={() => open(p.url)}>Open on GitHub</Btn></div>; })}
          <p className="dim">{commits > 0 ? `${plural(commits, "commit")}, ${pushed ? "pushed" : "not pushed by this session"}.` : prs.length ? "No commit command was recorded." : b.files.length ? "Files were edited and nothing was committed." : "No files were edited."}</p>
          {last && <div className="trm-said"><Fold><Markdown text={last.reply.slice(0, 2000)} /></Fold></div>}
        </div>
      </Card>

      <Card>
        <dl className="trm-figures">
          {figures.map((x) => <div key={x.label}><dt>{x.label}</dt><dd>{x.value}</dd><dd className={"trm-sub " + (x.tone ?? "")}>{x.note}</dd></div>)}
        </dl>
        {all.length > 1 && <Run steps={all} jump={jump} />}
      </Card>

      {(failures.length > 0 || circles.length > 0) && (
        <Card>
          <CardHead title="Needs a look" right={failures.length ? plural(failures.length, "kind") + " of failure" : undefined} />
          <ul className="trm-list">
            {failures.slice(0, SHOWN).map((g) => (
              <li key={g.id}><button onClick={() => jump(g.id)}>
                <span><b>{g.title}</b><small className="mono">{g.line}</small></span>
                <em className="bad">{g.run ? `Ran ${g.run.count} times, ${g.run.failed} failed` : g.count > 1 ? `Failed ${g.count} times` : "Failed"}</em>
              </button></li>
            ))}
            {circles.map((r) => (
              <li key={r.id}><button onClick={() => jump(r.id)}><span><b className="mono">{r.what}</b></span><em>Ran {r.count} times</em></button></li>
            ))}
          </ul>
          {failures.length > SHOWN && <p className="trm-more faint">And {failures.length - SHOWN} more. Use Next failure in Steps to go through them.</p>}
        </Card>
      )}

      {(byKey.length > 0 || slowest.length > 0) && (
        <div className="trm-pair">
          {byKey.length > 0 && <Card>
            <CardHead title="Where the tool time went" />
            <div className="trm-body"><ul className="trs-bars">{byKey.map((k) => <li key={k.key}><span title={k.key}>{k.key}</span><Meter value={k.ms / top} /><b>{msDuration(k.ms)}</b><small>{k.count}×</small></li>)}</ul></div>
          </Card>}
          {slowest.length > 0 && <Card>
            <CardHead title="Slowest steps" />
            <ul className="trm-list">{slowest.map(({ span, id, turn }) => (
              <li key={id}><button onClick={() => jump(id)}><span><b>{span.title}</b><small>Prompt {turn.id + 1}{span.failed ? ", failed" : ""}</small></span><em>{msDuration(span.ms)}</em></button></li>
            ))}</ul>
          </Card>}
        </div>
      )}
    </div>
  );
}

/** Every step in order, as tall as it was slow and red where it failed. Long sessions share a bar between neighbours. */
function Run({ steps, jump }: { steps: Step[]; jump: (id: string) => void }) {
  const size = Math.ceil(steps.length / BARS);
  const bars = Array.from({ length: Math.ceil(steps.length / size) }, (_, i) => {
    const list = steps.slice(i * size, (i + 1) * size);
    const bad = list.filter((x) => x.span.failed);
    const pick = bad[0] ?? list.reduce((a, c) => (c.span.ms > a.span.ms ? c : a));
    const ms = list.reduce((s, x) => s + x.span.ms, 0);
    const label = list.length === 1 ? `${pick.span.title}, ${msDuration(ms)}${bad.length ? ", failed" : ""}`
      : `Steps ${i * size + 1} to ${i * size + list.length}, ${msDuration(ms)}${bad.length ? `, ${bad.length} failed` : ""}`;
    return { id: pick.id, ms, bad: bad.length > 0, label };
  });
  const tallest = Math.max(1, ...bars.map((x) => x.ms));
  return (
    <figure className="trm-run">
      <div>{bars.map((x) => (
        // Square root, so one long test run does not flatten everything else.
        <button key={x.id} className={x.bad ? "bad" : ""} title={x.label} aria-label={x.label} tabIndex={x.bad ? 0 : -1} onClick={() => jump(x.id)}>
          <i style={{ height: `${Math.max(10, Math.sqrt(x.ms / tallest) * 100)}%` }} />
        </button>
      ))}</div>
      <figcaption className="faint"><span>First step</span><span>Taller took longer, red failed. Click to open.</span><span>Last step</span></figcaption>
    </figure>
  );
}
