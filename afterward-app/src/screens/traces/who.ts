// What to call a running agent, shared by the Live list and the Swarm view.
import type { LiveAgent } from "./types";

/** A folder in few words: the last two parts, or the project and its worktree. */
export function folder(cwd: string): string {
  const tree = cwd.match(/([^/]+)\/\.(?:claude\/)?worktrees\/([^/]+)/);
  if (tree) return `${tree[1]}, worktree ${tree[2]}`;
  const parts = cwd.replace(/^\/(Users|home)\/[^/]+/, "~").split("/").filter(Boolean);
  return parts.slice(-2).join("/");
}
export const name = (a: LiveAgent) => a.title ?? `${a.kind} in ${a.cwd ? folder(a.cwd) : "no folder"}`;
export const growing = (a: LiveAgent) => {
  const first = a.memory[0]?.[1], last = a.memory[a.memory.length - 1]?.[1];
  return !!first && !!last && last > first * 1.5 && last - first > 300e6;
};
export const total = (list: LiveAgent[]) => list.reduce((s, a) => s + a.rss, 0);
