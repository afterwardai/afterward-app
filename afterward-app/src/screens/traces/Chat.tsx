// Messages as a conversation: you on the right, the agent on the left with what it said between steps and the tool calls it made.
// Long sessions have thousands of steps, so a prompt is only drawn once it is near the screen.
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ToolLogo } from "../../brand";
import { Ico } from "../../icons";
import { agentId } from "../../links";
import { Markdown } from "../../Markdown";
import { clock, duration, money, msDuration } from "./fmt";
import { errorLine, stepId, SLOW_MS } from "./layout";
import { ICON } from "./Steps";
import { Code } from "./parts";
import type { DetailBody, Span, Turn } from "./types";

type Block = { k: "say"; text: string } | { k: "calls"; calls: { span: Span; i: number }[] };

/** The agent's turn in order: what it said, then the run of tool calls that followed, and so on. */
function blocks(t: Turn): Block[] {
  const out: Block[] = [];
  t.spans.forEach((span, i) => {
    if (span.say) out.push({ k: "say", text: span.say });
    const last = out[out.length - 1];
    if (last?.k === "calls") last.calls.push({ span, i });
    else out.push({ k: "calls", calls: [{ span, i }] });
  });
  return out;
}

interface Props { b: DetailBody; agent: string; onOpen: (id: string) => void }

export function Chat({ b, agent, onOpen }: Props) {
  const [calls, setCalls] = useState(true);
  const id = agentId(agent) ?? "";
  return (
    <div className="ch-root">
      <div className="ch-bar">
        <span className="faint">{b.turns.length} prompt{b.turns.length === 1 ? "" : "s"}, {b.tool_calls.toLocaleString()} tool calls</span>
        <label className="tr-check"><input type="checkbox" checked={calls} onChange={(e) => setCalls(e.target.checked)} />Show tool calls</label>
      </div>
      {b.turns.map((t, n) => (
        <Lazy key={t.id} now={n < 5} guess={140 + t.spans.length * (calls ? 18 : 4)}>
          <Exchange t={t} agent={agent} agentKey={id} calls={calls} onOpen={onOpen} />
        </Lazy>
      ))}
    </div>
  );
}

/** Draws its children once it is close to the viewport, and keeps its height until then so the scrollbar stays honest. */
function Lazy({ now, guess, children }: { now: boolean; guess: number; children: ReactNode }) {
  const [on, setOn] = useState(now);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (on || !box.current) return;
    const io = new IntersectionObserver(([e]) => { if (e.isIntersecting) setOn(true); }, { rootMargin: "1600px 0px" });
    io.observe(box.current);
    return () => io.disconnect();
  }, [on]);
  return <div ref={box} style={on ? undefined : { minHeight: guess }}>{on && children}</div>;
}

function Exchange({ t, agent, agentKey, calls, onOpen }: { t: Turn; agent: string; agentKey: string; calls: boolean; onOpen: (id: string) => void }) {
  const parts = useMemo(() => blocks(t), [t]);
  const failed = t.spans.filter((s) => s.failed).length;
  const at = new Date(new Date(t.at).getTime() + t.seconds * 1000).toISOString();
  return (
    <section className="ch-x" aria-label={`Prompt ${t.id + 1}`}>
      <div className="ch-me">
        <div className="ch-bubble"><Markdown text={t.prompt} /></div>
        <small className="faint">You, {clock(t.at)}, prompt {t.id + 1}</small>
      </div>
      <div className="ch-ai">
        <span className="ch-av" aria-hidden="true"><ToolLogo id={agentKey} name={agent} size={18} /></span>
        <div className="ch-col">
          {parts.map((p, i) => p.k === "say"
            ? <div className="ch-say" key={i}><Markdown text={p.text} /></div>
            : calls && <Calls key={i} t={t} list={p.calls} onOpen={onOpen} />)}
          {t.reply && <div className="ch-reply"><Markdown text={t.reply} /></div>}
          <small className="faint ch-meta">{agent}, {clock(at)}. Worked {duration(t.seconds)}, {t.spans.length} step{t.spans.length === 1 ? "" : "s"}, {money(t.cost)}{failed ? `, ${failed} failed` : ""}</small>
        </div>
      </div>
    </section>
  );
}

/** A run of tool calls: one line when it is a single call, a fold of lines when it is several. */
function Calls({ t, list, onOpen }: { t: Turn; list: { span: Span; i: number }[]; onOpen: (id: string) => void }) {
  const [open, setOpen] = useState(list.length === 1 || list.some((c) => c.span.failed));
  const failed = list.filter((c) => c.span.failed).length;
  const ms = list.reduce((a, c) => a + c.span.ms, 0);
  if (list.length === 1) return <Call t={t} c={list[0]} onOpen={onOpen} />;
  return (
    <div className="ch-calls">
      <button className="ch-fold" aria-expanded={open} onClick={() => setOpen(!open)}>
        <Ico name="chevron" size={14} still />
        <span>Ran {list.length} steps</span>
        {failed > 0 && <em className="bad">{failed} failed</em>}
        <small>{list.slice(0, 3).map((c) => c.span.title).join(", ")}{list.length > 3 ? ", …" : ""}</small>
        <span className="num">{msDuration(ms)}</span>
      </button>
      {open && <div className="ch-list">{list.map((c) => <Call key={c.i} t={t} c={c} onOpen={onOpen} />)}</div>}
    </div>
  );
}

const CLIP = 1200;
const clip = (s: string) => (s.length > CLIP ? s.slice(0, CLIP) + "\n…" : s);

function Call({ t, c, onOpen }: { t: Turn; c: { span: Span; i: number }; onOpen: (id: string) => void }) {
  const s = c.span;
  const [open, setOpen] = useState(false);
  return (
    <div className={"ch-call" + (s.failed ? " failed" : "")}>
      <button className="ch-callh" aria-expanded={open} onClick={() => setOpen(!open)}>
        <span className="trs-ic"><Ico name={s.failed ? "warn" : ICON[s.kind]} size={14} still /></span>
        <span className="ch-cmain"><b>{s.title}</b>{s.failed ? <small className="bad mono">{errorLine(s)}</small> : s.target && s.target !== s.title && <small className="mono">{s.target}</small>}</span>
        {(s.added > 0 || s.removed > 0) && <span className="trs-delta"><i className="ok">+{s.added}</i> <i className="bad">−{s.removed}</i></span>}
        <span className={"trs-time" + (s.ms >= SLOW_MS ? " warn" : "")}>{msDuration(s.ms)}</span>
      </button>
      {open && (
        <div className="ch-cbody">
          {s.input && <Code text={clip(s.input)} />}
          {s.output && <><small className="faint">{s.failed ? "It failed with" : "It came back with"}</small><Code text={clip(s.output)} /></>}
          <button className="btn" onClick={() => onOpen(stepId(t.id, c.i))}>Open in Steps</button>
        </div>
      )}
    </div>
  );
}
