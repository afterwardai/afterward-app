// Warnings and errors the agents hit: failed tools, declined permissions, API errors.
import { useState } from "react";
import { Card, Page, Seg, Tag, useLoad } from "../../kit";
import { dateTimeSec, int } from "./fmt";
import { tr } from "./api";
import { sampleLogs } from "./sample";
import { SearchBox, useDebounced } from "./parts";
import { focusSession } from "./History";
import type { Logs } from "./types";

const LEVELS = [{ id: "all", label: "All" }, { id: "warn", label: "Warnings" }, { id: "error", label: "Errors" }];

export function LogsPage({ go }: { go: (area: string, page?: string) => void }) {
  const [level, setLevel] = useState("all");
  const [query, setQuery] = useState("");
  const q = useDebounced(query, 300);
  const state = useLoad(() => tr<Logs>("logs", { level, query: q, limit: 300 }, () => sampleLogs(level, q)), [level, q], 20_000);
  return (
    <Page title="Logs" subtitle="Failures and warnings from every agent session" state={state}>
      {(l) => {
        const peak = Math.max(...l.slots.map((s) => s[0] + s[1]), 1);
        return (
          <>
            <Card pad>
              <div className="tr-activity-h"><span><b>{int(l.errors24)}</b> <span className="dim">errors in the last 24 hours</span></span>
                <span className="tr-legend"><span><i className="ag0" />Errors</span><span><i className="ag2" />Other events</span></span></div>
              <div className="tr-chart"><div className="tr-bars slim" role="img" aria-label={`${l.errors24} errors in the last 24 hours, in half-hour slots`}>
                {l.slots.map(([e, o], i) => <span key={i} className="tr-col static" title={`${e} errors, ${o} other`}>
                  {o > 0 && <i className="ag2" style={{ height: `${Math.max(4, (o / peak) * 100)}%` }} />}{e > 0 && <i className="ag0" style={{ height: `${Math.max(4, (e / peak) * 100)}%` }} />}</span>)}
              </div><div className="tr-axis faint"><span>24 hours ago</span><span>Now</span></div></div>
            </Card>
            <div className="tr-filters wrap">
              <SearchBox value={query} onChange={setQuery} placeholder="Search messages or projects" busy={query !== q} width={300} />
              <Seg value={level} onChange={setLevel} options={LEVELS} />
              <span className="grow" /><span className="faint">{int(l.shown)} of {int(l.total)} · last {l.days} days</span>
            </div>
            <Card>
              {l.lines.length === 0 ? <p className="empty tr-pad">{l.total === 0 ? "No warnings or errors in the last 30 days." : "Nothing matches. Clear the search or choose All."}</p> : (
                <div className="tbl-wrap"><table className="tbl tr-logs">
                  <thead><tr><th style={{ width: 150 }}>Time</th><th style={{ width: 90 }}>Level</th><th>Message</th><th style={{ width: 160 }}>Project</th></tr></thead>
                  <tbody>{l.lines.map((x) => (
                    <tr key={x.id} className="click" tabIndex={0} title={x.session} onClick={() => { focusSession(x.file); go("sessions", "history") }}
                      onKeyDown={(e) => { if (e.key === "Enter") { focusSession(x.file); go("sessions", "history") } }}>
                      <td className="dim mono">{dateTimeSec(x.at)}</td>
                      <td><Tag tone={x.level === "error" ? "red" : x.level === "warn" ? "amber" : undefined}>{x.level === "warn" ? "Warning" : x.level === "error" ? "Error" : "Info"}</Tag></td>
                      <td className="mono"><span className="tr-clip">{x.message}</span></td>
                      <td className="dim">{x.project}</td>
                    </tr>))}</tbody>
                </table></div>
              )}
            </Card>
          </>
        );
      }}
    </Page>
  );
}
