import type { ComponentType } from "react";
import "./style.css";
import { HistoryPage } from "./History";
import { PromptsPage } from "./Prompts";
import { LivePage } from "./Live";
import { LogsPage } from "./Logs";
import { TraceSearch } from "./Search";

type Screen = ComponentType<{ go: (area: string, page?: string) => void }>;

/** Every Traces page has the one search above it. */
const withSearch = (Page: Screen): Screen => (props) => <><div className="ts-top"><TraceSearch /></div><Page {...props} /></>;

export const pages: Record<string, Screen> = {
  "sessions/history": withSearch(() => <HistoryPage />),
  "sessions/prompts": withSearch(PromptsPage),
  "sessions/live": withSearch(() => <LivePage />),
  "sessions/logs": withSearch(LogsPage),
};
