// Which agent the app is looking at. "" means all of them. The sidebar picker sets it; pages with an agent filter read it,
// so the picker and a page's own filter always agree. It is remembered between launches.
import { useSyncExternalStore } from "react";

const KEY = "afterward.scope";
const CHANGED = "afterward:scope";

const read = () => { try { return localStorage.getItem(KEY) ?? ""; } catch { return ""; } };
const subscribe = (f: () => void) => {
  window.addEventListener(CHANGED, f); window.addEventListener("storage", f);
  return () => { window.removeEventListener(CHANGED, f); window.removeEventListener("storage", f); };
};

export function setScope(id: string) {
  try { if (id) localStorage.setItem(KEY, id); else localStorage.removeItem(KEY); } catch { /* storage blocked: the choice lasts until reload */ }
  window.dispatchEvent(new Event(CHANGED));
}

export const useScope = (): [string, (id: string) => void] => [useSyncExternalStore(subscribe, read), setScope];

// Session logs name agents in short form; the picker and the catalog use ids.
const LOG_NAMES: Record<string, string> = { claude: "Claude", codex: "Codex", pi: "Pi", opencode: "OpenCode" };
export const logName = (id: string) => (id ? LOG_NAMES[id] ?? id : "");
