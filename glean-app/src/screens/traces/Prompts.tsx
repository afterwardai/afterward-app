// Every prompt you sent, with what it cost the agent to answer.
import { useState } from "react";
import { Card, Page, Seg, useLoad } from "../../kit";
import { ago, tokens } from "../../format";
import { duration, int, money } from "./fmt";
import { tr } from "./api";
import { samplePrompts } from "./sample";
import { SearchBox, useDebounced } from "./parts";
import { focusSession } from "./History";
import type { Pattern, Prompts } from "./types";

const SORTS = [{ id: "newest", label: "Newest" }, { id: "longest", label: "Longest work" }, { id: "replies", label: "Most replies" }, { id: "tokens", label: "Most tokens" }, { id: "cost", label: "Highest cost" }];

export function PromptsPage({ go }: { go: (area: string, page?: string) => void }) {
  const [query, setQuery] = useState("");
  const q = useDebounced(query, 300);
  const [sort, setSort] = useState("newest");
  const state = useLoad(() => tr<Prompts>("prompts", { query: q, sort, limit: 300 }, () => samplePrompts(q, sort)), [q, sort], 30_000);
  return (
    <Page title="Prompts" subtitle="What you asked, and how hard the agent worked to answer" state={state}>
      {(p) => (
        <>
          <Facts p={p.pattern} />
          <div className="tr-filters wrap">
            <SearchBox value={query} onChange={setQuery} placeholder="Search prompts or projects" busy={query !== q} width={300} />
            <Seg value={sort} onChange={setSort} options={SORTS} />
            <span className="grow" /><span className="faint">{int(p.shown)} of {int(p.total)} · last {p.days} days · {money(p.total_cost)}</span>
          </div>
          <Card>
            {p.rows.length === 0 ? <p className="empty tr-pad">{p.total === 0 ? "No prompts in the last 30 days. Talk to an agent and they appear here." : "No prompts match. Clear the search."}</p> : (
              <div className="tbl-wrap"><table className="tbl tr-prompts">
                <thead><tr><th>Prompt</th><th className="right">Words</th><th className="right">Replies</th><th className="right">Agent worked</th><th className="right">Tokens</th><th className="right">Cost</th><th className="right">Sent</th></tr></thead>
                <tbody>{p.rows.map((r) => (
                  <tr key={r.id} className="click" tabIndex={0} onClick={() => { focusSession(r.file); go("sessions", "history") }}
                    onKeyDown={(e) => { if (e.key === "Enter") { focusSession(r.file); go("sessions", "history") } }}>
                    <td><b className="tr-clip" title={r.text}>{r.text}</b><small className="faint">{r.project}{r.wait_before > 60 ? ` · agent waited ${duration(r.wait_before)} for you` : ""}</small></td>
                    <td className="right dim">{int(r.words)}</td>
                    <td className="right">{int(r.turns)}</td>
                    <td className="right">{duration(r.seconds)}</td>
                    <td className="right" title={`${int(r.in_tokens)} in, ${int(r.out_tokens)} out`}>{tokens(r.in_tokens + r.out_tokens)}</td>
                    <td className="right">{money(r.cost)}</td>
                    <td className="right dim">{ago(r.at)}</td>
                  </tr>))}</tbody>
              </table></div>
            )}
          </Card>
        </>
      )}
    </Page>
  );
}

function Facts({ p }: { p: Pattern }) {
  const x = (a: number, b: number) => (b > 0 ? `${(a / b).toFixed(1)}x` : "–");
  const cards: { k: string; v: string; note: string }[] = [
    { k: "Naming a file", v: `${p.file_turns.toFixed(1)} replies`, note: p.plain_n && p.file_n ? `against ${p.plain_turns.toFixed(1)} without one (${x(p.plain_turns, p.file_turns)} more work), over ${int(p.file_n + p.plain_n)} prompts` : "Not enough prompts to compare yet" },
    { k: "Short prompts", v: `${p.short_turns.toFixed(1)} replies`, note: p.short_n && p.long_n ? `against ${p.long_turns.toFixed(1)} for long ones, split at ${int(p.median_words)} words` : "Not enough prompts to compare yet" },
    { k: "Your median prompt", v: `${int(p.median_words)} words`, note: "Across the last 30 days" },
  ];
  return <div className="tr-facts">{cards.map((c) => <Card pad key={c.k}><span className="faint">{c.k}</span><span className="fig">{c.v}</span><span className="dim">{c.note}</span></Card>)}</div>;
}
