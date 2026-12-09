import type { ComponentType } from "react";
import "./style.css";
import { Tools } from "./Tools";
import { Skills } from "./Skills";
import { Mcp } from "./Mcp";
import { Hooks } from "./Hooks";
import { Budgets } from "./Budgets";
import { Safety } from "./Safety";

export const pages: Record<string, ComponentType<{ go: (area: string, page?: string) => void }>> = {
  "agents/safety": () => <Safety />,
  "agents/tools": ({ go }) => <Tools go={go} />,
  "agents/skills": () => <Skills />,
  "agents/mcp": () => <Mcp />,
  "agents/hooks": () => <Hooks />,
  "agents/budgets": () => <Budgets />,
};
