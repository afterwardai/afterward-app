import { Ico, iconFor } from "../../icons";
import { Btn, Card, Empty, Page, Tag, useLoad } from "../../kit";
import { call } from "../../api";
import { Meter } from "./charts";
import { Foot, Tiles, meta, type Go } from "./common";
import { dur, money0, pct, plural } from "./fmt";
import { findingsSample } from "./samples";
import type { FindingsData, Tip } from "./types";

const GROUP: Record<Tip["group"], string> = { agent: "Agent choice", harness: "Tools and hooks", habit: "Habits" };

export default function Findings({ go }: { go: Go }) {
  const state = useLoad(() => call<FindingsData>("insights", "findings", {}, findingsSample), []);
  const act = async (method: "dismiss" | "restore", t?: Tip) => { await call("insights", method, t ? { id: t.title, body: t.body } : {}, () => null); state.reload(); };
  const m = meta("findings");

  return (
    <Page title={m.title} subtitle={m.subtitle} state={state}
      actions={state.data && state.data.dismissed > 0 ? <Btn icon="undo" onClick={() => act("restore")} title="Show findings you dismissed">Show {state.data.dismissed} dismissed</Btn> : undefined}>
      {(d) => {
        const s = d.summaries;
        return <>
          <Tiles tiles={[
            { label: "Spent this week", value: money0(s.spent_week), note: "at API list prices", onClick: () => go("insights", "cost") },
            { label: "Typical turn", value: s.median_turn ? dur(s.median_turn) : "–", note: "median, last 30 days", onClick: () => go("insights", "speed") },
            { label: "Tool calls that fail", value: s.fail_rate === null ? "–" : pct(s.fail_rate), note: `of ${plural(s.tool_calls, "call")}`, onClick: () => go("insights", "reliability") },
            { label: "Long sessions", value: String(s.big_context), note: "passed 150K tokens", onClick: () => go("insights", "context") },
          ]} />
          {d.tips.length === 0
            ? <Empty title={d.sessions < 5 ? "Not enough sessions yet" : "Nothing to change right now"}>
              {d.sessions < 5 ? "Findings compare agents and tools across your own history. Use an agent for a few more sessions and they appear here." : "Your agents, tools and habits look fine over the last 30 days. Check back after more sessions."}</Empty>
            : (["agent", "harness", "habit"] as const).map((g) => {
              const tips = d.tips.filter((t) => t.group === g);
              return tips.length === 0 ? null : (
                <Card key={g}>
                  <div className="ch"><b className="with-ico"><Ico name={iconFor(GROUP[g])} />{GROUP[g]}</b><span className="faint">{plural(tips.length, "finding")}</span></div>
                  <div className="in-rows">
                    {tips.map((t) => (
                      <div key={t.title} className="in-find">
                        <div><b>{t.title}</b> {t.save && <Tag tone="green">{t.save}</Tag>}<p className="dim" style={{ margin: "4px 0 0" }}>{t.body}</p></div>
                        <span className="val">{t.value}<small className="faint" style={{ display: "block", fontWeight: 400 }}>{t.caption}</small></span>
                        <button className="in-x" onClick={() => act("dismiss", t)} aria-label={`Dismiss: ${t.title}`}>Dismiss</button>
                        <div className="meter"><Meter value={t.fraction} label={`${t.title}: ${t.value} ${t.caption}`} /></div>
                        <span className="faint" style={{ gridColumn: "1 / -1", fontSize: 12 }}>{t.why}</span>
                        <span style={{ gridColumn: "1 / -1" }}><Btn icon="eye" onClick={() => go(t.goto.area, t.goto.page)}>{t.action}</Btn></span>
                      </div>
                    ))}
                  </div>
                </Card>
              );
            })}
          <Foot>{plural(d.sessions, "session")} read. Everything here comes from logs on this Mac and nothing is sent anywhere.</Foot>
        </>;
      }}
    </Page>
  );
}
