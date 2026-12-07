import { useEffect, useMemo, useRef, useState } from "react";
import { AREAS } from "../../nav";
import { call } from "../../api";
import { applyAppearance, type Look } from "./appearance";
import { RUN_SETUP_EVENT } from "./General";

interface Item { id: string; group: "Go to" | "Actions"; title: string; subtitle: string; kind: string; run: () => void }

/** ⌘K or Ctrl+K toggles the palette. Call from the component that owns the `open` state. */
export function usePaletteShortcut(toggle: () => void) {
  useEffect(() => {
    const h = (e: KeyboardEvent) => { if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") { e.preventDefault(); toggle(); } };
    window.addEventListener("keydown", h); return () => window.removeEventListener("keydown", h);
  }, [toggle]);
}

/** Every page in nav.ts, plus a few actions. Port of App/Palette.swift (workspaces and sessions come from their modules). */
export default function Palette({ open, onClose, go }: { open: boolean; onClose: () => void; go: (area: string, page?: string) => void }) {
  const [q, setQ] = useState("");
  const [at, setAt] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLUListElement>(null);

  const items = useMemo<Item[]>(() => {
    const look = (l: Look, title: string): Item => ({ id: `look-${l}`, group: "Actions", title, subtitle: "Settings, Look", kind: "Action", run: () => { applyAppearance(l); call("settings", "set", { key: "appearance", value: l }, () => ({})); } });
    const pages: Item[] = AREAS.flatMap((a) => a.pages.map((p, i) => ({
      id: `go-${a.id}-${p.id}`, group: "Go to" as const, title: i === 0 && a.pages.length === 1 ? a.label : i === 0 ? `${a.label}: ${p.label}` : `${a.label}: ${p.label}`, subtitle: p.subtitle, kind: "Page", run: () => go(a.id, p.id),
    })));
    return [
      ...pages,
      { id: "act-budget", group: "Actions", title: "Set a daily budget", subtitle: "Agents, Budgets", kind: "Action", run: () => go("agents", "budgets") },
      { id: "act-scan", group: "Actions", title: "Scan skills for risky scripts", subtitle: "Agents, Skills", kind: "Action", run: () => go("agents", "skills") },
      { id: "act-mcp", group: "Actions", title: "Find MCP servers you never call", subtitle: "Agents, MCP servers", kind: "Action", run: () => go("agents", "mcp") },
      { id: "act-detect", group: "Actions", title: "Look for agents again", subtitle: "Agents", kind: "Action", run: () => { call("agents", "tools", { refresh: true }, () => ({})); go("agents", "tools"); } },
      look("light", "Use the light look"), look("dark", "Use the dark look"), look("system", "Match my Mac's look"),
      { id: "act-setup", group: "Actions", title: "Run setup again", subtitle: "Look for agents and project folders from the start", kind: "Action", run: () => window.dispatchEvent(new CustomEvent(RUN_SETUP_EVENT)) },
      { id: "act-data", group: "Actions", title: "Show Afterward's data folder", subtitle: "Settings, Privacy and data", kind: "Action", run: async () => { const r = await call<{ dir: string }>("settings", "data_info", undefined, () => ({ dir: "" })); if (r.data.dir) call("settings", "reveal", { path: r.data.dir }, () => ({})); } },
    ];
  }, [go]);

  const shown = useMemo(() => {
    const t = q.trim().toLowerCase();
    return (t ? items.filter((i) => i.title.toLowerCase().includes(t) || i.subtitle.toLowerCase().includes(t)) : items).slice(0, 14);
  }, [items, q]);

  useEffect(() => { if (open) { setQ(""); setAt(0); setTimeout(() => input.current?.focus(), 0); } }, [open]);
  useEffect(() => { setAt(0); }, [q]);
  useEffect(() => { list.current?.querySelector<HTMLElement>(`[data-i="${at}"]`)?.scrollIntoView({ block: "nearest" }); }, [at]);
  if (!open) return null;

  const run = (i?: Item) => { if (!i) return; onClose(); i.run(); };
  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") { e.preventDefault(); onClose(); }
    else if (e.key === "ArrowDown" || (e.ctrlKey && e.key === "n")) { e.preventDefault(); setAt((a) => Math.min(a + 1, shown.length - 1)); }
    else if (e.key === "ArrowUp" || (e.ctrlKey && e.key === "p")) { e.preventDefault(); setAt((a) => Math.max(a - 1, 0)); }
    else if (e.key === "Enter") { e.preventDefault(); run(shown[at]); }
  };
  let last = "";
  return (
    <div className="scrim center pal-scrim" onClick={onClose}>
      <div className="card pal" role="dialog" aria-modal="true" aria-label="Command palette" onClick={(e) => e.stopPropagation()} onKeyDown={onKey}>
        <div className="pal-in">
          <input ref={input} className="pal-input" placeholder="Go to a page or run an action" aria-label="Search pages and actions" role="combobox" aria-expanded="true" aria-controls="pal-list" aria-activedescendant={shown[at] ? `pal-${shown[at].id}` : undefined} value={q} onChange={(e) => setQ(e.target.value)} />
          <kbd>esc</kbd>
        </div>
        <ul id="pal-list" ref={list} role="listbox" className="pal-list">
          {shown.map((i, n) => {
            const head = i.group !== last ? i.group : null; last = i.group;
            return (
              <li key={i.id} role="presentation">
                {head && <div className="pal-group">{head}</div>}
                <div id={`pal-${i.id}`} role="option" aria-selected={n === at} data-i={n} className={"pal-item" + (n === at ? " on" : "")} onMouseMove={() => setAt(n)} onClick={() => run(i)}>
                  <span className="grow"><b>{i.title}</b>{i.subtitle && <small>{i.subtitle}</small>}</span><span className="faint">{i.kind}</span>
                </div>
              </li>);
          })}
          {shown.length === 0 && <li className="empty" role="presentation">Nothing matches "{q}".</li>}
        </ul>
        <div className="pal-foot faint"><span>↵ Open</span><span>↑↓ Move</span><span>esc Close</span></div>
      </div>
    </div>
  );
}
