import type { ComponentType } from "react";
import "./style.css";
import Advisor from "./Advisor";
import Context from "./Context";
import Cost from "./Cost";
import Findings from "./Findings";
import Machine from "./Machine";
import Reliability from "./Reliability";
import Speed from "./Speed";

export const pages: Record<string, ComponentType<{ go: (area: string, page?: string) => void }>> = {
  "insights/findings": Findings,
  "insights/cost": Cost,
  "insights/speed": Speed,
  "insights/reliability": Reliability,
  "insights/context": Context,
  "insights/advisor": Advisor,
  "insights/machine": Machine,
};
