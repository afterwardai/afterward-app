import type { ComponentType } from "react";
import "./style.css";
import { Apps } from "./Apps";
import { Files } from "./Files";
import { Containers } from "./Containers";
import { Models } from "./Models";

export const pages: Record<string, ComponentType<{ go: (area: string, page?: string) => void }>> = {
  "cleanup/apps": () => <Apps />,
  "cleanup/files": () => <Files />,
  "cleanup/containers": () => <Containers />,
  "cleanup/models": () => <Models />,
};
