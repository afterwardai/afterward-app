import type { ComponentType } from "react";
import "./style.css";
import { HistoryPage } from "./History";
import { PromptsPage } from "./Prompts";
import { LivePage } from "./Live";
import { LogsPage } from "./Logs";

export const pages: Record<string, ComponentType<{ go: (area: string, page?: string) => void }>> = {
  "sessions/history": () => <HistoryPage />,
  "sessions/prompts": PromptsPage,
  "sessions/live": () => <LivePage />,
  "sessions/logs": LogsPage,
};
