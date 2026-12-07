// Mirrors App/Areas.swift. `tabs` show in the page header; every page in `pages` shows in the sidebar sub-list.
export interface PageDef { id: string; label: string; subtitle: string; action?: string }
export interface AreaDef { id: string; label: string; icon: string; pages: PageDef[] }

export const AREAS: AreaDef[] = [
  { id: "today", label: "Today", icon: "M8 5.5a2.5 2.5 0 100 5 2.5 2.5 0 000-5zM8 1.5v2M8 12.5v2M1.5 8h2M12.5 8h2", pages: [
    { id: "briefing", label: "Briefing", subtitle: "What needs you, and what you can get back or save" } ] },
  { id: "sessions", label: "Traces", icon: "M3 4h10M3 8h10M3 12h6", pages: [
    { id: "history", label: "Sessions", subtitle: "Every agent session on this Mac, searchable" },
    { id: "prompts", label: "Prompts", subtitle: "Every prompt you sent, and how long the agent worked on it" },
    { id: "live", label: "Live", subtitle: "Agents running right now" },
    { id: "logs", label: "Logs", subtitle: "What failed, what you declined and what was compacted, across recent sessions" } ] },
  { id: "insights", label: "Insights", icon: "M3 13V9M7 13V4M11 13V7", pages: [
    { id: "findings", label: "Findings", subtitle: "What to change, from your last 30 days of sessions" },
    { id: "cost", label: "Cost", subtitle: "Estimated at public API list prices, from your local session logs", action: "Export CSV" },
    { id: "speed", label: "Speed", subtitle: "How long agents take, and where the time goes" },
    { id: "reliability", label: "Reliability", subtitle: "What fails, what loops, and what costs you retries" },
    { id: "context", label: "Context", subtitle: "How full the window gets, and what the cache saves" },
    { id: "advisor", label: "Advisor", subtitle: "What your own history says about which agent and tools to use" },
    { id: "machine", label: "Machine", subtitle: "What agents cost this Mac" } ] },
  { id: "cleanup", label: "Cleanup", icon: "M3 4.5h10M6 4.5V3h4v1.5M4.5 4.5l.7 8.5h5.6l.7-8.5", pages: [
    { id: "overview", label: "Storage map", subtitle: "Your disk, and what you can clear" },
    { id: "clean", label: "Smart scan", subtitle: "Junk, developer clutter and agent data, sorted by what losing it would cost" },
    { id: "apps", label: "Apps", subtitle: "Uninstall apps, and everything they left behind" },
    { id: "files", label: "Files", subtitle: "Large and old files, duplicates and the folder map" },
    { id: "containers", label: "Containers", subtitle: "Docker and OrbStack: images, stopped containers, volumes and build cache, one by one" },
    { id: "models", label: "Models", subtitle: "Local AI models and caches: what each costs, what is duplicated, what to move off this disk" },
    { id: "optimize", label: "Optimize", subtitle: "What starts with your Mac, and routine maintenance" },
    { id: "automate", label: "Automations", subtitle: "Rules that run by themselves, and what they did" } ] },
  { id: "agents", label: "Agents", icon: "M3 3h10v10H3zM6 6h4v4H6z", pages: [
    { id: "tools", label: "Agents", subtitle: "Every agent on this Mac" },
    { id: "skills", label: "Skills", subtitle: "What your agents can load, checked for risky scripts" },
    { id: "mcp", label: "MCP servers", subtitle: "What each server adds to every session, and whether it is used" },
    { id: "hooks", label: "Hooks", subtitle: "Commands that run around an agent's tool use" },
    { id: "budgets", label: "Budgets", subtitle: "Spend limits for you, then for each agent" } ] },
  { id: "settings", label: "Settings", icon: "M8 5.5a2.5 2.5 0 100 5 2.5 2.5 0 000-5zM8 1.5l1 1.8 2-.4.6 2 1.9.8-.8 1.9 1.3 1.6-1.6 1.3.2 2-2 .2-1 1.8L8 13l-1.6 1.1-1-1.8-2-.2.2-2L2 8.8l1.3-1.6-.8-1.9 1.9-.8.6-2 2 .4z", pages: [
    { id: "general", label: "General", subtitle: "Preferences for this Mac" } ] },
];
export const area = (id: string) => AREAS.find((a) => a.id === id)!;
export type Route = { area: string; page: string };
