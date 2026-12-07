// One icon set for the whole app: Kubai Icons, line style (MIT, https://github.com/kubai087/kubai-icons).
// Screens name an icon; size, weight and hover motion are decided here. The motion plays when the parent is hovered.
import {
  Activity, AppWindow, ArrowUp, BroomSparkles, Brain, Bot, ChartColumnIncreasing, Check, Coins, Container, Download, Eye, FileSearch,
  HardDrive, History, ListChecks, MemoryStick, Radar, Route, Settings, ShieldAlert, Sparkles, Stop, Sun, Sync, TimerReset, Trash,
} from "kubai-icons-react/line";

const ICONS = {
  today: Sun, traces: Route, insights: ChartColumnIncreasing, cleanup: BroomSparkles, agents: Bot, settings: Settings,
  scan: Radar, refresh: Sync, trash: Trash, trace: Route, stop: Stop, eye: Eye, check: Check, up: ArrowUp, export: Download,
  disk: HardDrive, memory: MemoryStick, warn: ShieldAlert, activity: Activity, spend: Coins, sessions: ListChecks, history: History,
  files: FileSearch, models: Brain, containers: Container, apps: AppWindow, automate: TimerReset, savings: Sparkles,
};
export type IconName = keyof typeof ICONS;

export function Ico({ name, size = 16 }: { name: IconName; size?: number }) {
  const I = ICONS[name];
  return <I className="ico" size={size} strokeWidth={1.8} trigger="parent" />;
}
