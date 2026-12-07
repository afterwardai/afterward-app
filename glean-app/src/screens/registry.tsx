import type { ComponentType } from "react";
import { pages as traces } from "./traces";
import { pages as insights } from "./insights";
import { pages as disk } from "./disk";
import { pages as library } from "./library";
import { pages as agents } from "./agents";
import { pages as settings } from "./settings";

/** Keys are "area/page" (ids from nav.ts). Each module owns its own folder and exports `pages`. */
export const REGISTRY: Record<string, ComponentType<{ go: (area: string, page?: string) => void }>> = {
  ...traces, ...insights, ...disk, ...library, ...agents, ...settings,
};
