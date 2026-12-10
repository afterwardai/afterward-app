// One icon set for the whole app: Kubai Icons, line style (MIT, https://github.com/kubai087/kubai-icons).
// Screens name an icon; size, weight and hover motion are decided here. The motion plays when the parent is hovered.
import {
  Activity, AppWindow, ArrowUp, BroomSparkles, Brain, Bot, ChartColumnIncreasing, Check, Coins, Container, Download, Eye, FileSearch,
  HardDrive, History, ListChecks, MemoryStick, Radar, Route, Settings, ShieldAlert, Sparkles, Stop, Sun, Sync, TimerReset, Trash,
  Archive, BatteryMedium, Clock, Copy, Cpu, File, FolderOpen, Gauge, GitCompare, Layers, Network, Play, Plus, Power, Server, Share2, Undo, Webhook, Wrench, Bell, Terminal, Search, PencilLine, Globe, FileText, ListTodo, CircleHelp, ChevronRight,
} from "kubai-icons-react/line";

const ICONS = {
  today: Sun, traces: Route, insights: ChartColumnIncreasing, cleanup: BroomSparkles, agents: Bot, settings: Settings,
  scan: Radar, refresh: Sync, trash: Trash, trace: Route, stop: Stop, eye: Eye, check: Check, up: ArrowUp, export: Download,
  disk: HardDrive, memory: MemoryStick, warn: ShieldAlert, activity: Activity, spend: Coins, sessions: ListChecks, history: History,
  files: FileSearch, models: Brain, containers: Container, apps: AppWindow, automate: TimerReset, savings: Sparkles,
  archive: Archive, battery: BatteryMedium, clock: Clock, copy: Copy, cpu: Cpu, file: File, folder: FolderOpen, speed: Gauge, compare: GitCompare,
  layers: Layers, network: Network, play: Play, plus: Plus, power: Power, server: Server, share: Share2, undo: Undo, hook: Webhook, tools: Wrench, bell: Bell,
  terminal: Terminal, search: Search, edit: PencilLine, web: Globe, doc: FileText, plan: ListTodo, ask: CircleHelp, chevron: ChevronRight,
};
export type IconName = keyof typeof ICONS;

/** `still` skips the hover motion, for long lists where hundreds of icons would each carry a listener. */
export function Ico({ name, size = 16, still = false }: { name: IconName; size?: number; still?: boolean }) {
  const I = ICONS[name];
  return <I className="ico" size={size} strokeWidth={1.8} trigger={still ? "none" : "parent"} />;
}

// Card titles and number tiles get their icon from their words, so every screen picks the same one for the same thing.
// First match wins, so the narrower phrases come first.
const WORDS: [RegExp, IconName][] = [
  [/mcp|server/i, "server"], [/hook/i, "hook"], [/skill/i, "savings"], [/volume|disk|room|space|size|drive|storage/i, "disk"],
  [/spen[dt]|cost|money|month|budget|price/i, "spend"], [/memory|swap/i, "memory"], [/cpu|process/i, "cpu"], [/network/i, "network"], [/power|battery|energy/i, "battery"],
  [/fail|error|risk|install|stuck|finding|worth|orphan|never|declin|loop/i, "warn"], [/cache|context|compaction|token|full/i, "layers"],
  [/speed|time|turn|first edit|long|slow|full sessions|health|typical/i, "speed"], [/session|history|recent|removed|cleanup|did|period before/i, "history"],
  [/agent|running|working|codex|claude/i, "agents"], [/app/i, "apps"], [/model/i, "models"], [/container|image|docker|runtime/i, "containers"],
  [/archive|snapshot/i, "archive"], [/folder|home/i, "folder"], [/file|config|leftover|duplicate/i, "file"], [/start|login/i, "power"],
  [/maintenance|tool|setup|set up/i, "tools"], [/clear|reclaim|safe|trash/i, "trash"], [/rule|automat/i, "automate"], [/prompt|reply|replies|asked/i, "traces"],
];
export const iconFor = (title: unknown): IconName => (typeof title === "string" && WORDS.find(([re]) => re.test(title))?.[1]) || "activity";
