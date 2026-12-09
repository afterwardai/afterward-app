import type { ComponentType } from "react";
import "./style.css";
import { Automate } from "./Automate";
import { Optimize } from "./Optimize";
import { SmartScan } from "./SmartScan";
import { StorageMap } from "./Storage";

export const pages: Record<string, ComponentType<{ go: (area: string, page?: string) => void }>> = {
  "cleanup/overview": StorageMap,
  "cleanup/clean": SmartScan,
  "cleanup/optimize": Optimize,
  "cleanup/automate": Automate,
};
