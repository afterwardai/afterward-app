// One box at the top of Traces that finds sessions, prompts, running agents and logged problems by any text they hold.
// ⌘K (or ⌘F, or /) jumps here on Traces pages; ⌘K again from the box opens the command palette.
import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { ago } from "../../format";
import { href, navigate } from "../../links";
import { tr } from "./api";
import { useDebounced } from "./parts";
import { sampleSearch, type Hit, type HitKind, type Range, type SearchResults } from "./fuzzy";

const KIND_NOTE: Record<HitKind, string> = { session: "Session", prompt: "Prompt", live: "Running", log: "Problem" };

/** `text` with the character ranges marked. Ranges count code points, as the Rust side does. */
export function Marked({ text, ranges }: { text: string; ranges: Range[] }) {
  if (!ranges.length) return <>{text}</>;
  const chars = Array.from(text), out: ReactNode[] = [];
  let at = 0;
  ranges.forEach(([a, b], i) => {
    if (a > at) out.push(chars.slice(at, a).join(""));
    out.push(<mark key={i} className="ts-mark">{chars.slice(a, b).join("")}</mark>);
    at = b;
  });
  if (at < chars.length) out.push(chars.slice(at).join(""));
  return <>{out}</>;
}

export function open(h: Hit) {
  const p = h.open;
  if (p.page === "logs" && p.problem) navigate(href("sessions", "logs", { problem: p.problem, reveal: "1" }));
  else if (p.page === "history" && p.session) navigate(href("sessions", "history", { session: p.session }));
  else navigate(href("sessions", p.page));
}

/** Typing in a field, so a bare "/" is text and not the shortcut. */
const typing = (t: EventTarget | null) => t instanceof HTMLElement && (t.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(t.tagName));

export function TraceSearch() {
  const [query, setQuery] = useState("");
  const q = useDebounced(query.trim(), 140);
  const [res, setRes] = useState<SearchResults | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [openList, setOpenList] = useState(false);
  const [at, setAt] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const asked = useRef(0);

  // Caught before the palette's own ⌘K listener, which only sees the key when this lets it through: pressed again from this
  // box, or from any other field (the palette's own input included), ⌘K still opens and closes the command palette.
  useEffect(() => {
    const h = (e: globalThis.KeyboardEvent) => {
      const mod = (e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey, k = e.key.toLowerCase();
      if ((mod && k === "k" && !typing(e.target)) || (mod && k === "f") || (e.key === "/" && !e.metaKey && !e.ctrlKey && !typing(e.target))) {
        e.preventDefault(); e.stopPropagation(); input.current?.focus(); input.current?.select(); setOpenList(true);
      }
    };
    window.addEventListener("keydown", h, true); return () => window.removeEventListener("keydown", h, true);
  }, []);

  // Only the answer to the latest question is shown, however the replies arrive.
  useEffect(() => {
    if (!q) { setRes(null); setError(null); return; }
    const n = ++asked.current;
    tr<SearchResults>("search", { query: q, limit: 6 }, () => sampleSearch(q, 6))
      .then((r) => { if (n === asked.current) { setRes(r.data); setError(null); setAt(0); } })
      .catch((e) => { if (n === asked.current) setError(String(e)); });
  }, [q]);

  const hits = useMemo(() => res?.groups.flatMap((g) => g.hits) ?? [], [res]);
  useEffect(() => { list.current?.querySelector<HTMLElement>(`[data-i="${at}"]`)?.scrollIntoView({ block: "nearest" }); }, [at]);

  const pending = !!query.trim() && (query.trim() !== q || res?.query !== q) && !error;
  const go = (h?: Hit) => { if (!h) return; setOpenList(false); input.current?.blur(); open(h); };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") { e.preventDefault(); if (query && openList) setQuery(""); else { setOpenList(false); input.current?.blur(); } }
    else if (e.key === "ArrowDown") { e.preventDefault(); setOpenList(true); setAt((a) => Math.min(a + 1, hits.length - 1)); }
    else if (e.key === "ArrowUp") { e.preventDefault(); setAt((a) => Math.max(a - 1, 0)); }
    else if (e.key === "Enter") { e.preventDefault(); if (!pending) go(hits[at]); }
  };

  const show = openList;
  let n = -1;
  return (
    <div className="ts">
      <label className="ts-field">
        <svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="7" cy="7" r="4.5" /><path d="M10.5 10.5L14 14" /></svg>
        <input ref={input} value={query} placeholder="Search sessions, prompts, agents and logs" aria-label="Search all of Traces"
          role="combobox" aria-expanded={show} aria-controls="ts-list" aria-autocomplete="list"
          aria-activedescendant={show && hits[at] ? `ts-${at}` : undefined}
          onChange={(e) => { setQuery(e.target.value); setOpenList(true); }} onFocus={() => setOpenList(true)} onBlur={() => setOpenList(false)} onKeyDown={onKey} />
        {pending ? <i className="tr-busy" aria-label="Searching" />
          : query ? <button type="button" aria-label="Clear search" onClick={() => { setQuery(""); input.current?.focus(); }}>×</button>
          : <kbd className="ts-kbd" aria-hidden="true">⌘K</kbd>}
      </label>
      {show && (
        <div className="ts-pop card" role="presentation" onMouseDown={(e) => e.preventDefault()}>
          <div id="ts-list" role="listbox" aria-label="Results" ref={list} className="ts-list">
            {!query.trim() && <p className="ts-note">Find a session, prompt, running agent or logged problem by any text in it: a title, project, branch, file, command or error. Typos are fine.</p>}
            {error && <p className="ts-note bad">Could not search: {error}</p>}
            {query.trim() && res && res.query === q && !hits.length && !error && (
              <p className="ts-note"><b>Nothing matches “{q}”.</b><br /><span className="faint">Try fewer letters, or another word from the title, folder or command.</span></p>)}
            {res && res.query === q && res.groups.map((g) => (
              <div key={g.kind} role="group" aria-label={g.label}>
                <div className="ts-group"><span>{g.label}</span><span className="faint">{g.total > g.hits.length ? `${g.hits.length} of ${g.total}` : g.total}</span></div>
                {g.hits.map((h) => {
                  const i = ++n;
                  return (
                    <div key={h.kind + h.id} id={`ts-${i}`} data-i={i} role="option" aria-selected={i === at} className={"ts-item" + (i === at ? " on" : "")}
                      onMouseMove={() => i !== at && setAt(i)} onClick={() => go(h)}>
                      <span className="ts-main">
                        <b className="ts-title"><Marked text={h.title} ranges={h.title_ranges} /></b>
                        {h.snippet && <span className="ts-snip"><em>{h.field}</em><Marked text={h.snippet} ranges={h.snippet_ranges} /></span>}
                        {h.subtitle && <small className="faint">{h.subtitle}</small>}
                      </span>
                      <span className="ts-side faint"><span>{KIND_NOTE[h.kind]}</span>{h.at && <span>{ago(h.at)}</span>}</span>
                    </div>
                  );
                })}
              </div>
            ))}
          </div>
          {hits.length > 0 && (
            <div className="ts-foot faint">
              <span>↵ Open</span><span>↑↓ Move</span><span>esc Close</span><span className="grow" />
              <span>{res!.total} {res!.total === 1 ? "match" : "matches"} in {res!.took_ms < 1 ? "<1" : Math.round(res!.took_ms)} ms</span>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
