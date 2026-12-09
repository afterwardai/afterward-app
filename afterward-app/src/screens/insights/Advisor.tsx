import { Ico, iconFor } from "../../icons";
import { Btn, Card, Empty, Page, Tag, useLoad } from "../../kit";
import { call } from "../../api";
import { Foot, meta, type Go } from "./common";
import { money, money0, plural } from "./fmt";
import { advisorSample } from "./samples";
import type { AdvisorData } from "./types";
import { Fragment } from "react";
import { AgentLink, Go as Link, href } from "../../links";

// What a row is decides which screen holds its details.
const HARNESS: [string, string, string][] = [["MCP server", "mcp", "server"], ["Skill", "skills", "skill"], ["Hook", "hooks", "hook"]];
function HarnessLink({ name, what }: { name: string; what: string }) {
  const to = HARNESS.find(([kind]) => what.startsWith(kind));
  return to ? <Link to={href("agents", to[1], { [to[2]]: name })}>{name}</Link> : <>{name}</>;
}

export default function Advisor({ go }: { go: Go }) {
  const state = useLoad(() => call<AdvisorData>("insights", "advisor", {}, advisorSample), []);
  const m = meta("advisor");
  return (
    <Page title={m.title} subtitle={m.subtitle} state={state}
      actions={<><Btn onClick={() => go("agents", "mcp")}>MCP servers</Btn><Btn onClick={() => go("agents", "hooks")}>Hooks</Btn></>}>
      {(d) => {
        const used = d.agents.filter((a) => d.rows.some((r) => r.cells[a.id]));
        const cols = `minmax(140px, 1.1fr) repeat(${used.length}, minmax(110px, 1fr)) minmax(180px, 1.4fr)`;
        return <>
          <p className="in-lede">{d.monthly > 0 ? `Switching the right kinds of work could save about ${money0(d.monthly)} a month, judging by ${plural(d.sessions, "session")} of your own.` : `Compared across ${plural(d.sessions, "session")} of your own. No switch stands out yet.`}</p>
          {d.rows.length === 0 ? <Empty title="Not enough history yet">Each kind of work needs at least {d.min_sessions} sessions before agents can be compared. Keep using your agents and this fills in.</Empty> :
            <Card>
              <div className="ch"><b className="with-ico"><Ico name={iconFor("Cost per session, by kind of work")} />Cost per session, by kind of work</b><span className="faint">median, best value highlighted</span></div>
              <div className="in-scroll"><div className="in-matrix-wrap">
                <div className="in-matrix head" style={{ gridTemplateColumns: cols }}><span>Work</span>{used.map((a) => <span key={a.id}><AgentLink name={a.name} id={a.id} /></span>)}<span>Suggestion</span></div>
                {d.rows.map((r) => (
                  <div key={r.kind} className="in-matrix" style={{ gridTemplateColumns: cols }}>
                    <div><b>{r.kind}</b><span className="in-sub">{plural(r.total, "session")}</span></div>
                    {used.map((a) => { const c = r.cells[a.id]; return c
                      ? <div key={a.id} className={`in-cell ${r.best === a.id ? "best" : ""}`}><b>{money(c.cost)}</b><small className="faint">{c.n} sessions, {Math.round(c.minutes)} min</small></div>
                      : <div key={a.id} className="in-cell none">–</div>; })}
                    <span className="dim">{r.tip}{r.saving > 0 && <> <Tag tone="green">{money0(r.saving)} a month</Tag></>}</span>
                  </div>
                ))}
              </div></div>
            </Card>}
          <Card>
            <div className="ch"><b className="with-ico"><Ico name={iconFor("Tools and hooks")} />Tools and hooks</b><span className="faint">what you have set up, and whether it gets used</span></div>
            {d.harness.length === 0 ? <div className="in-body"><p className="dim">No MCP servers, skills or hooks found in your agent settings.</p></div> :
              <div className="in-rows">{d.harness.map((h, i) => <div key={i} className="in-row"><div className="grow" style={{ minWidth: 0 }}><b><HarnessLink name={h.name} what={h.what} /></b><span className="in-sub">{h.what.split(" · ").map((part, j) => <Fragment key={j}>{j > 0 && " · "}<AgentLink name={part} size={12} /></Fragment>)}</span></div><div className="end"><span className="dim mono">{h.usage}</span><Tag tone={h.tone === "amber" ? "amber" : h.tone === "blue" ? "blue" : undefined}>{h.status}</Tag></div></div>)}</div>}
          </Card>
          <Foot>Comparisons use the title of each session to guess the kind of work, so treat them as a prompt to try something, not a verdict.</Foot>
        </>;
      }}
    </Page>
  );
}
