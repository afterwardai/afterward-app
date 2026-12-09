import type { ComponentType } from "react";
import "./style.css";
import { General } from "./General";
import { initAppearance } from "./appearance";

// Apply the saved look as soon as the app loads, not when Settings is first opened.
initAppearance();

export const pages: Record<string, ComponentType<{ go: (area: string, page?: string) => void }>> = {
  "settings/general": ({ go }) => <General go={go} />,
};
