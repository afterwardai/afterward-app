import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { call } from "../../api";
import { Loading } from "../../brand";
import { Btn, useLoad } from "../../kit";
import "./style.css";
import { CardArt, stories, type Story } from "./cards";
import { copy, save } from "./export";
import { monthName } from "./format";
import { sampleMonths } from "./sample";
import type { Month, Show } from "./types";

const SECONDS = 7;
const still = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;
/** A month to compare with must be whole. */
const comparable = (months: Month[], i: number) => {
  const m = months[i], b = months[i + 1];
  if (!b || m.partial || m.in_progress || b.partial) return null;
  const [y, n] = m.month.split("-").map(Number);
  return b.month === (n === 1 ? `${y - 1}-12` : `${y}-${String(n - 1).padStart(2, "0")}`) ? b : null;
};

/** The one way in: a button that opens the month's cards over the page. Nothing is read until then. */
export function WrappedButton() {
  const [open, setOpen] = useState(false);
  return <>
    <Btn icon="play" onClick={() => setOpen(true)} title="Your month with your agents, as cards you can share">Wrapped</Btn>
    {open && <Viewer onClose={() => setOpen(false)} />}
  </>;
}

function Viewer({ onClose }: { onClose: () => void }) {
  const { data, sample, error } = useLoad(() => call<Month[]>("wrapped", "months", undefined, sampleMonths));
  const [picked, setPicked] = useState<string | null>(null);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => { box.current?.focus(); }, []);
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [onClose]);
  // Open on the last finished month; the running one is a choice.
  const fallback = Math.max(0, data?.findIndex((m) => !m.in_progress) ?? 0);
  const found = data?.findIndex((m) => m.month === picked) ?? -1;
  const index = found >= 0 ? found : fallback;
  const month = data?.[index];
  return (
    <div ref={box} className="wr-full" role="dialog" aria-modal="true" aria-label="Wrapped" tabIndex={-1}>
      <header className="wr-top" data-tauri-drag-region>
        {data && month
          ? <select className="wr-month" aria-label="Month" value={month.month} onChange={(e) => setPicked(e.target.value)}>
            {data.map((m) => <option key={m.month} value={m.month}>{monthName(m.month)}{m.in_progress ? " (so far)" : m.partial ? " (partial)" : ""}</option>)}
          </select>
          : <span />}
        {sample && <span className="wr-note">Sample data</span>}
        <button className="wr-round" aria-label="Close" title="Close" onClick={onClose}><Glyph d="M6 6l12 12M18 6L6 18" /></button>
      </header>
      {!data
        ? <div className="wr-blank">{error ? <><b>The months could not be read</b><span>{error}</span></> : <Loading label="Adding up your months…" />}</div>
        : month
          ? <StoryView key={month.month} month={month} before={comparable(data, index)} />
          : <div className="wr-blank"><b>Nothing to wrap yet</b><span>Use a coding agent or run a cleanup, and this month appears here.</span></div>}
    </div>
  );
}

const Glyph = ({ d, solid }: { d: string; solid?: boolean }) =>
  <svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true" fill={solid ? "currentColor" : "none"} stroke={solid ? "none" : "currentColor"} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"><path d={d} /></svg>;

function StoryView({ month, before }: { month: Month; before: Month | null }) {
  // On your own screen everything is shown; pictures start private.
  const cards = useMemo(() => stories(month, before, { projects: true, prompts: true }), [month, before]);
  const [at, setAt] = useState(0);
  const [playing, setPlaying] = useState(() => !still());
  const [sharing, setSharing] = useState(false);
  const step = useCallback((d: number) => setAt((n) => Math.max(0, Math.min(cards.length - 1, n + d))), [cards.length]);
  const i = Math.min(at, cards.length - 1);
  const last = i === cards.length - 1;
  const running = playing && !sharing && !last;
  const toggle = useCallback(() => { if (last) { setAt(0); setPlaying(true); } else setPlaying((p) => !p); }, [last]);

  useEffect(() => {
    if (sharing) return;
    const key = (e: KeyboardEvent) => {
      if (e.target instanceof HTMLSelectElement || e.metaKey || e.ctrlKey) return;
      if (e.key === "ArrowRight") step(1);
      else if (e.key === "ArrowLeft") step(-1);
      else if (e.key === " " && !(e.target instanceof HTMLButtonElement)) { e.preventDefault(); toggle(); }
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [step, toggle, sharing]);

  return (
    <>
      <div className="wr-middle">
        <button className="wr-round" aria-label="Previous card" title="Previous" onClick={() => step(-1)} disabled={i === 0}><Glyph d="M15 5l-7 7 7 7" /></button>
        <div className="wr-stage">
          <div className="wr-progress" role="group" aria-label="Cards">
            {cards.map((c, n) => (
              <button key={c.id} aria-label={c.title} aria-current={n === i || undefined} title={c.title} onClick={() => setAt(n)}>
                <span><i className={n < i ? "done" : n === i ? (running ? "run" : "on") : ""} style={{ animationDuration: `${SECONDS}s` }} onAnimationEnd={() => step(1)} /></span>
              </button>
            ))}
          </div>
          <div className="wr-frame">
            <CardArt key={cards[i].id} month={month} story={cards[i]} />
            <button className="wr-hit left" aria-label="Previous card" tabIndex={-1} onClick={() => step(-1)} disabled={i === 0} />
            <button className="wr-hit right" aria-label="Next card" tabIndex={-1} onClick={() => step(1)} disabled={last} />
          </div>
        </div>
        <button className="wr-round" aria-label="Next card" title="Next" onClick={() => step(1)} disabled={last}><Glyph d="M9 5l7 7-7 7" /></button>
      </div>
      <footer className="wr-bottom">
        <div className="wr-actions">
          <button className="wr-round" aria-label={last ? "Replay" : playing ? "Pause" : "Play"} title={last ? "Replay" : playing ? "Pause" : "Play"} onClick={toggle}>
            {last ? <Glyph d="M4 12a8 8 0 1 0 2.5-5.8M4 4v5h5" /> : playing ? <Glyph solid d="M7 5h3.5v14H7zM13.5 5H17v14h-3.5z" /> : <Glyph solid d="M8 5l11 7-11 7z" />}
          </button>
          <button className="wr-share-btn" onClick={() => setSharing(true)}>Share this card</button>
        </div>
        <p className="wr-note">Made on this Mac. Nothing is uploaded.</p>
      </footer>
      {sharing && <Share month={month} before={before} id={cards[i].id} onClose={() => setSharing(false)} />}
    </>
  );
}

/** Shows exactly the picture that will be saved. */
function Share({ month, before, id, onClose }: { month: Month; before: Month | null; id: string; onClose: () => void }) {
  const [show, setShow] = useState<Show>({ projects: false, prompts: false });
  const [said, setSaid] = useState<string | null>(null);
  const svg = useRef<SVGSVGElement | null>(null);
  const story: Story | undefined = stories(month, before, show).find((s) => s.id === id);
  useEffect(() => {
    // Heard first, so Escape closes this box and leaves the cards open behind it.
    const key = (e: KeyboardEvent) => { if (e.key === "Escape") { e.stopImmediatePropagation(); onClose(); } };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [onClose]);
  if (!story) return null;
  const run = (work: (el: SVGSVGElement) => Promise<string>) => () => {
    if (svg.current) work(svg.current).then(setSaid, (e) => setSaid(`That did not work: ${e instanceof Error ? e.message : e}`));
  };
  const toggle = (key: keyof Show, label: string) => (
    <label><input type="checkbox" checked={show[key]} onChange={(e) => { setShow({ ...show, [key]: e.target.checked }); setSaid(null); }} />{label}</label>
  );
  return (
    <div className="scrim center" onClick={onClose}>
      <div className="modal card pad wr-share" role="dialog" aria-modal="true" aria-label="Share this card" onClick={(e) => e.stopPropagation()}>
        <b className="mtitle">Share this card</b>
        <div className="wr-preview"><CardArt month={month} story={story} svgRef={(el) => { svg.current = el; }} /></div>
        <div className="wr-opts">{toggle("projects", "Show project names")}{toggle("prompts", "Show prompts")}</div>
        <p className="faint" role="status">{said ?? "The picture is what you see above."}</p>
        <div className="acts"><Btn onClick={onClose}>Close</Btn><Btn icon="copy" onClick={run(copy)}>Copy image</Btn><Btn primary onClick={run((el) => save(el, `afterward-wrapped-${month.month}-${id}`))}>Save image</Btn></div>
      </div>
    </div>
  );
}
