// Mirrors afterward-core wrapped::Month.
export interface Share { name: string; sessions: number; tokens: number; cost: number }
export interface Month {
  month: string;
  sessions: number;
  prompts: number;
  active_days: number;
  agent_seconds: number;
  days: { tokens: number; cost: number; seconds: number }[];
  hours: number[];
  tokens: { input: number; output: number; cache_read: number; cache_write: number };
  cost: number;
  cache_saved: number;
  agents: Share[];
  models: Share[];
  projects: Share[];
  tools: { name: string; calls: number }[];
  tool_calls: number;
  tool_errors: number;
  longest_run: { seconds: number; date: string; project: string; prompt: string } | null;
  context: { start_tokens: number; peak_tokens: number; compactions: number; heaviest_tool: string; heaviest_share: number };
  cleanup: { bytes: number; runs: number; items: number; best_day: string; best_day_bytes: number; kinds: { name: string; bytes: number }[] };
  logs_from: string | null;
  counted_through: string;
  in_progress: boolean;
  partial: boolean;
}

/** What a picture may show. Both are off until the person turns them on. */
export interface Show { projects: boolean; prompts: boolean }
