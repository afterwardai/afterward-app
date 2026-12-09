// Every screen, and every thing on a screen, has an address: #/area/page?key=value.
// The address is the source of truth for what is open, so a link, the back button and a reload agree.
import { useCallback, useSyncExternalStore, type KeyboardEvent, type ReactNode } from "react";
import { ToolLogo } from "./brand";
import { area } from "./nav";

type Params = Record<string, string>;
const CHANGED = "afterward:route";

export function href(a: string, page?: string, params?: Params): string {
  const def = area(a === "traces" ? "sessions" : a) ?? area("today");
  const query = new URLSearchParams(params).toString();
  return `#/${def.id}/${page ?? def.home ?? def.pages[0].id}${query ? "?" + query : ""}`;
}

function parse(hash: string) {
  const [path, query] = hash.replace(/^#\/?/, "").split("?");
  const [a, p] = path.split("/");
  const def = area(a) ?? area("today");
  return { area: def.id, page: def.pages.some((x) => x.id === p) ? p : def.home ?? def.pages[0].id, params: new URLSearchParams(query) };
}

const subscribe = (f: () => void) => {
  window.addEventListener("hashchange", f); window.addEventListener(CHANGED, f);
  return () => { window.removeEventListener("hashchange", f); window.removeEventListener(CHANGED, f); };
};
const useHash = () => useSyncExternalStore(subscribe, () => window.location.hash);

export const useRoute = () => { const r = parse(useHash()); return { area: r.area, page: r.page }; };
export const navigate = (to: string) => { window.location.hash = to; };

/** One value in the address. Setting it replaces the entry, so closing a drawer does not add history. */
export function useParam(key: string): [string | null, (v: string | null) => void] {
  const value = parse(useHash()).params.get(key);
  const set = useCallback((v: string | null) => {
    const r = parse(window.location.hash);
    if (v === null) r.params.delete(key); else r.params.set(key, v);
    window.history.replaceState(null, "", href(r.area, r.page, Object.fromEntries(r.params)));
    window.dispatchEvent(new Event(CHANGED));
  }, [key]);
  return [value, set];
}

// A link inside a clickable row must not also trigger the row.
const keepKey = (e: KeyboardEvent) => { if (e.key === "Enter" || e.key === " ") e.stopPropagation(); };

export function Go({ to, children, className, title }: { to: string; children: ReactNode; className?: string; title?: string }) {
  return <a className={"elink" + (className ? " " + className : "")} href={to} title={title} onClick={(e) => e.stopPropagation()} onKeyDown={keepKey}>{children}</a>;
}

// Catalog ids and names (afterward-core agents/catalog.rs). Session logs use the short names.
const CATALOG: [string, string][] = [
  ["claude", "Claude Code"], ["conductor", "Conductor"], ["codex", "Codex"], ["superset", "Superset"], ["pi", "Pi"], ["zcode", "ZCode"],
  ["cursor", "Cursor"], ["goose", "Goose"], ["gemini", "Gemini CLI"], ["aider", "Aider"], ["grok", "Grok"], ["opencode", "OpenCode"],
];
export const agentId = (name: string) => {
  const n = name.trim().toLowerCase();
  return CATALOG.find(([id, label]) => id === n || label.toLowerCase() === n)?.[0] ?? null;
};

/** An agent or harness: its logo and name, linking to its page. Anything that is not one stays plain text. */
export function AgentLink({ name, id, size = 14 }: { name: string; id?: string; size?: number }) {
  const known = agentId(id ?? "") ?? agentId(name);
  if (!known) return <>{name}</>;
  return <Go to={href("agents", "tools", { agent: known })} className="agent-link" title={`Open ${name}`}><ToolLogo id={known} name={name} size={size} />{name}</Go>;
}

export const sessionHref = (file: string) => href("sessions", "history", { session: file });
export const projectHref = (project: string) => href("sessions", "history", { project });

export const SessionLink = ({ file, children }: { file: string; children: ReactNode }) =>
  file ? <Go to={sessionHref(file)} title="Open this trace">{children}</Go> : <>{children}</>;

export const ProjectLink = ({ name }: { name: string }) =>
  name ? <Go to={projectHref(name)} title={`Sessions in ${name}`}>{name}</Go> : null;
