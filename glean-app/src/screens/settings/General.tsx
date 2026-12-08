import type { IconName } from "../../icons";
import { Loading } from "../../brand";
import { useEffect, useState, type ReactNode } from "react";
import { Btn, Card, Confirm, PageHead, SampleBanner, Seg, Tag } from "../../kit";
import { call } from "../../api";
import { bytes } from "../../format";
import { sampleData, sampleRoots, usePrefs, type DataInfo, type NotifyState, type Prefs, type Root } from "./data";

type Go = (area: string, page?: string) => void;
type Tab = "general" | "agents" | "cleanup" | "budgets" | "notifications" | "privacy";
const TABS: { id: Tab; label: string; icon: IconName }[] = [
  { id: "general", label: "General", icon: "settings" }, { id: "agents", label: "Agents", icon: "agents" }, { id: "cleanup", label: "Cleanup", icon: "cleanup" },
  { id: "budgets", label: "Budgets", icon: "spend" }, { id: "notifications", label: "Notifications", icon: "activity" }, { id: "privacy", label: "Privacy and data", icon: "eye" },
];
/** The shell listens for this to show first-run setup again. */
export const RUN_SETUP_EVENT = "glean:run-setup";

export function General({ go }: { go: Go }) {
  const { prefs, set, sample, error } = usePrefs();
  const [tab, setTab] = useState<Tab>("general");
  return (
    <div className="page">
      <PageHead title="Settings" subtitle="Preferences for this Mac" actions={<Seg value={tab} onChange={setTab} options={TABS} />} />
      {sample && <SampleBanner />}
      {error && <div className="sample" role="alert">{error}</div>}
      {!prefs ? <Loading compact label="Reading your settings…" /> : (
        <div className="st-body" role="tabpanel" aria-label={TABS.find((t) => t.id === tab)?.label}>
          {tab === "general" && <GeneralTab p={prefs} set={set} />}
          {tab === "agents" && <AgentsTab p={prefs} set={set} go={go} />}
          {tab === "cleanup" && <CleanupTab p={prefs} set={set} go={go} />}
          {tab === "budgets" && <BudgetsTab p={prefs} set={set} go={go} />}
          {tab === "notifications" && <NotificationsTab p={prefs} set={set} />}
          {tab === "privacy" && <PrivacyTab />}
        </div>)}
    </div>
  );
}

type Set = (patch: Partial<Prefs>) => void;

// MARK: Building blocks

function Group({ children, footer }: { children: ReactNode; footer?: string }) {
  return <section className="st-group"><Card>{children}</Card>{footer && <p className="dim st-foot">{footer}</p>}</section>;
}
function Row({ title, hint, children, off }: { title: string; hint?: ReactNode; children?: ReactNode; off?: boolean }) {
  return <div className={"st-row" + (off ? " off" : "")}><div className="st-text"><span className="st-title">{title}</span>{hint && <span className="dim">{hint}</span>}</div><div className="st-ctl">{children}</div></div>;
}
function Switch({ on, onChange, label, disabled }: { on: boolean; onChange: (v: boolean) => void; label: string; disabled?: boolean }) {
  return <button type="button" role="switch" aria-checked={on} aria-label={label} disabled={disabled} className="st-sw" onClick={() => onChange(!on)}><i /></button>;
}
function Select<T extends string | number | boolean>({ value, options, onChange, label, disabled }: { value: T; options: [string, T][]; onChange: (v: T) => void; label: string; disabled?: boolean }) {
  return <select className="search st-select" aria-label={label} disabled={disabled} value={String(value)} onChange={(e) => onChange(options.find(([, v]) => String(v) === e.target.value)![1])}>{options.map(([l, v]) => <option key={String(v)} value={String(v)}>{l}</option>)}</select>;
}
function Step({ value, min, max, step = 1, unit, onChange, label, off }: { value: number; min: number; max: number; step?: number; unit: string; onChange: (v: number) => void; label: string; off?: string }) {
  const clamp = (n: number) => Math.min(max, Math.max(min, n));
  return <span className="ag-num st-step"><Btn onClick={() => onChange(clamp(value - step))} disabled={value <= min} title="Lower">−</Btn>
    <output aria-label={label}>{value === 0 && off ? off : `${new Intl.NumberFormat().format(value)} ${unit}`}</output><Btn onClick={() => onChange(clamp(value + step))} disabled={value >= max} title="Raise">+</Btn></span>;
}

// MARK: General

function GeneralTab({ p, set }: { p: Prefs; set: Set }) {
  return (
    <>
      <Group>
        <Row title="Look" hint="Light is the default. Match my Mac follows your system setting.">
          <Seg value={p.appearance} onChange={(v) => set({ appearance: v })} options={[{ id: "light", label: "Light" }, { id: "dark", label: "Dark" }, { id: "system", label: "Match my Mac" }]} />
        </Row>
        <Row title="Sizes" hint="Decimal counts 1 GB as 1,000 MB, as macOS does. Binary counts 1 GiB as 1,024 MiB.">
          <Seg value={p.units} onChange={(v) => set({ units: v })} options={[{ id: "decimal", label: "Decimal" }, { id: "binary", label: "Binary" }]} />
        </Row>
        <Row title="Show in the menu bar" hint="If it is missing, your menu bar is full: macOS hides items that do not fit beside the notch."><Switch on={p.show_menu_bar} label="Show in the menu bar" onChange={(v) => set({ show_menu_bar: v })} /></Row>
        <Row title="What it says" hint="Next to the icon." off={!p.show_menu_bar}>
          <Select label="Menu bar text" disabled={!p.show_menu_bar} value={p.menu_bar_content} onChange={(v) => set({ menu_bar_content: v })} options={[["Safe to reclaim", "safe"], ["Today's spend", "spend"], ["Icon only", "icon"]]} />
        </Row>
        <Row title="Open at login" hint="Saved here; the app registers it with the system."><Switch on={p.launch_at_login} label="Open at login" onChange={(v) => set({ launch_at_login: v })} /></Row>
        <Row title="Keep the Dock icon" hint={p.show_menu_bar ? "Off keeps Afterward in the menu bar only." : "Needs the menu bar item, or there would be no way to open the app."}>
          <Switch on={p.show_dock_icon} label="Keep the Dock icon" disabled={!p.show_menu_bar} onChange={(v) => set({ show_dock_icon: v })} /></Row>
      </Group>
      <Group footer="Reads agent logs and project folders on this Mac.">
        <Row title="Scan"><Select label="Scan interval" value={p.scan_every_hours} onChange={(v) => set({ scan_every_hours: v })}
          options={[["Every hour", 1], ["Every 3 hours", 3], ["Every 6 hours", 6], ["Every 12 hours", 12], ["Every day", 24], ["Only when I ask", 0]]} /></Row>
        <Row title="Scan while on battery" off={p.scan_every_hours === 0}><Switch on={p.scan_on_battery} label="Scan while on battery" disabled={p.scan_every_hours === 0} onChange={(v) => set({ scan_on_battery: v })} /></Row>
        <Row title="Tell me when there is at least" hint="A background scan notifies once it finds this much that is safe to clear. It never clears anything." off={p.scan_every_hours === 0}>
          <Step label="Gigabytes before a notification" value={p.notify_min_gb} min={5} max={500} step={5} unit="GB" onChange={(v) => set({ notify_min_gb: v })} /></Row>
      </Group>
      <Group footer="A workspace with uncommitted changes is never marked safe to remove, however long it sits.">
        <Row title="Mark a workspace idle after"><Step label="Days until idle" value={p.stale_days} min={3} max={180} unit="days" onChange={(v) => set({ stale_days: v })} /></Row>
      </Group>
    </>
  );
}

// MARK: Agents

function AgentsTab({ p, set, go }: { p: Prefs; set: Set; go: Go }) {
  const [roots, setRoots] = useState<Root[]>([]);
  const [path, setPath] = useState("");
  const [total, setTotal] = useState(0);
  useEffect(() => {
    call<Root[]>("settings", "detect_roots", undefined, sampleRoots).then((r) => setRoots(r.data));
    call<{ tools: unknown[]; not_found: unknown[] }>("agents", "tools", {}, () => ({ tools: [1, 2, 3], not_found: [1, 2] })).then((r) => setTotal(r.data.tools.length + r.data.not_found.length));
  }, []);
  const mine = p.repo_roots ?? roots.map((r) => r.path);
  const enabled = p.tools_enabled?.length ?? total;
  const save = (list: string[]) => call("settings", "set_roots", { roots: list }, () => ({})).then(() => set({ repo_roots: list }));
  const add = (v: string) => { const t = v.trim(); if (t && !mine.includes(t)) save([...mine, t]); setPath(""); };
  return (
    <>
      <Group>
        <Row title="Agents tracked" hint={`${enabled}${total ? ` of ${total}` : ""} agents, and ${mine.length} project folder${mine.length === 1 ? "" : "s"}.`}><Btn onClick={() => go("agents", "tools")}>Choose…</Btn></Row>
        <Row title="Run setup again" hint="Look for agents and project folders from the start."><Btn icon="refresh" onClick={() => { set({ onboarded: false }); window.dispatchEvent(new CustomEvent(RUN_SETUP_EVENT)); }}>Run setup</Btn></Row>
      </Group>
      <Group footer="Afterward looks in these folders for git projects, to find project skills and workspaces.">
        <Row title="Project folders" hint={mine.length ? undefined : "None yet. Add the folder where your projects live."} />
        {mine.map((r) => <Row key={r} title={r.replace(/^\/(Users|home)\/[^/]+/, "~")} hint={roots.find((x) => x.path === r) ? `${roots.find((x) => x.path === r)!.repos} repos` : undefined}><Btn onClick={() => save(mine.filter((x) => x !== r))} title={`Stop looking in ${r}`}>Remove</Btn></Row>)}
        {roots.filter((r) => !mine.includes(r.path)).map((r) => <Row key={r.path} title={r.path.replace(/^\/(Users|home)\/[^/]+/, "~")} hint={`${r.repos} repos found`}><Btn icon="plus" onClick={() => add(r.path)}>Add</Btn></Row>)}
        <Row title="Add a folder"><form className="acts" onSubmit={(e) => { e.preventDefault(); add(path); }}>
          <input className="search" placeholder="/Users/you/Projects" aria-label="Folder path" value={path} onChange={(e) => setPath(e.target.value)} /><Btn icon="plus" onClick={() => add(path)} disabled={!path.trim()}>Add</Btn></form></Row>
      </Group>
    </>
  );
}

// MARK: Cleanup

function CleanupTab({ p, set, go }: { p: Prefs; set: Set; go: Go }) {
  const [path, setPath] = useState("");
  const add = () => { const t = path.trim(); if (t && !p.keep_folders.includes(t)) set({ keep_folders: [...p.keep_folders, t] }); setPath(""); };
  return (
    <>
      <Group>
        <Row title="Reclaim" hint="Rebuildable and On a remote items can be recreated, so deleting them frees the space at once.">
          <Select label="How reclaimed items are removed" value={p.reclaim_delete_now} onChange={(v) => set({ reclaim_delete_now: v })} options={[["Delete now", true], ["Move to Trash", false]]} /></Row>
        <Row title="Skip folders an agent has open" hint="Not a setting."><Tag>Always</Tag></Row>
        <Row title="Keep snapshots of unsaved work for"><Step label="Days to keep snapshots" value={p.vault_days} min={1} max={365} unit="days" onChange={(v) => set({ vault_days: v })} /></Row>
      </Group>
      <Group footer="These folders and everything inside them are never listed as cleanable and never removed, by you, a rule or an agent.">
        <Row title="Folders to keep"><form className="acts" onSubmit={(e) => { e.preventDefault(); add(); }}>
          <input className="search" placeholder="/Users/you/Documents/important" aria-label="Folder to keep" value={path} onChange={(e) => setPath(e.target.value)} /><Btn onClick={add} disabled={!path.trim()}>Keep</Btn></form></Row>
        {p.keep_folders.map((f) => <Row key={f} title={f.replace(/^\/(Users|home)\/[^/]+/, "~")}><Btn onClick={() => set({ keep_folders: p.keep_folders.filter((x) => x !== f) })} title={`Stop keeping ${f}`}>Remove</Btn></Row>)}
      </Group>
      <Group><Row title="Cleanup rules" hint="Run by themselves, only on things you could get back."><Btn onClick={() => go("cleanup", "automate")}>Open…</Btn></Row></Group>
    </>
  );
}

// MARK: Budgets

function BudgetsTab({ p, set, go }: { p: Prefs; set: Set; go: Go }) {
  const money = (v: number) => (v === 0 ? "Off" : `$${new Intl.NumberFormat().format(v)}`);
  return (
    <>
      <Group footer="0 turns a limit off. Estimated at public API list prices, from your session logs.">
        <Row title="Daily"><span className="ag-num st-step"><Btn onClick={() => set({ budget_daily: Math.max(0, p.budget_daily - 5) })} disabled={p.budget_daily <= 0}>−</Btn><output aria-label="Daily limit">{money(p.budget_daily)}</output><Btn onClick={() => set({ budget_daily: Math.min(1000, p.budget_daily + 5) })}>+</Btn></span></Row>
        <Row title="Weekly"><span className="ag-num st-step"><Btn onClick={() => set({ budget_weekly: Math.max(0, p.budget_weekly - 25) })} disabled={p.budget_weekly <= 0}>−</Btn><output aria-label="Weekly limit">{money(p.budget_weekly)}</output><Btn onClick={() => set({ budget_weekly: Math.min(5000, p.budget_weekly + 25) })}>+</Btn></span></Row>
      </Group>
      <Group>
        <Row title="Limits for each agent" hint={Object.keys(p.agent_budgets).length ? Object.entries(p.agent_budgets).map(([k, v]) => `${k} ${money(v)}`).join(", ") + " a day" : "None set."}><Btn onClick={() => go("agents", "budgets")}>Open Budgets…</Btn></Row>
      </Group>
    </>
  );
}

// MARK: Notifications

function NotificationsTab({ p, set }: { p: Prefs; set: Set }) {
  const [state, setState] = useState<NotifyState | null>(null);
  const load = () => call<NotifyState>("settings", "notify_state", undefined, () => ({ paused: false, paused_until: 0, digest_due: false, week_id: "" })).then((r) => setState(r.data));
  useEffect(() => { load(); }, []);
  const pause = async (until: number) => { await call("settings", "pause_alerts", { until }, () => ({})); set({ alerts_paused_until: until }); load(); };
  const tomorrow8 = () => { const d = new Date(); d.setDate(d.getDate() + (d.getHours() >= 8 ? 1 : 0)); d.setHours(8, 0, 0, 0); return d.getTime() / 1000; };
  const paused = p.alerts_paused_until > Date.now() / 1000;
  return (
    <>
      <Group footer="We send at most one disk alert a day unless free space drops fast. Finished sessions, scans and successful cleans stay silent.">
        <Row title="Disk and budget alerts" hint="With a button to fix it where we can."><Switch on={p.notify} label="Disk and budget alerts" onChange={(v) => set({ notify: v })} /></Row>
        <Row title="Agent alerts" hint="When an agent is waiting for you."><Switch on={p.notify_agents} label="Agent alerts" onChange={(v) => set({ notify_agents: v })} /></Row>
        <Row title="Weekly digest" hint="Friday at 5 pm, with Undo for anything rules cleaned."><Switch on={p.digest_enabled} label="Weekly digest" onChange={(v) => set({ digest_enabled: v })} /></Row>
        <Row title="When a rule runs"><Switch on={p.rules_notify} label="Notify when a rule runs" onChange={(v) => set({ rules_notify: v })} /></Row>
      </Group>
      <Group>
        <Row title="Alert when free space is below"><Step label="Free space floor" value={p.guard_floor_gb} min={5} max={500} step={5} unit="GB" onChange={(v) => set({ guard_floor_gb: v })} /></Row>
        <Row title="Alert when this much disappears in 10 minutes"><Step label="Disk drop rate" value={p.guard_rate_gb} min={1} max={100} unit="GB" onChange={(v) => set({ guard_rate_gb: v })} /></Row>
      </Group>
      <Group>
        <Row title="Pause alerts" hint={paused ? `Paused until ${new Date(p.alerts_paused_until * 1000).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })}.` : state?.digest_due ? "The weekly digest is due." : undefined}>
          <span className="acts"><Btn onClick={() => pause(Date.now() / 1000 + 3600)}>For 1 hour</Btn><Btn onClick={() => pause(tomorrow8())}>Until tomorrow morning</Btn><Btn icon="play" onClick={() => pause(0)} disabled={!paused}>Resume</Btn></span></Row>
      </Group>
    </>
  );
}

// MARK: Privacy

function PrivacyTab() {
  const [info, setInfo] = useState<DataInfo | null>(null);
  const [reset, setReset] = useState(false);
  useEffect(() => { call<DataInfo>("settings", "data_info", undefined, sampleData).then((r) => setInfo(r.data)); }, []);
  const show = (p: string) => call("settings", "reveal", { path: p }, () => ({}));
  const tilde = (s: string) => s.replace(/^\/(Users|home)\/[^/]+/, "~");
  return (
    <>
      <Group footer="Afterward reads logs on this Mac and never sends them anywhere.">
        <Row title="What it reads" hint="Session logs, agent settings and skills folders, git state in your project folders, and the sizes of folders agents and dev tools make." />
        {info?.reads.map((r) => <Row key={r.path} title={r.label} hint={<span className="mono">{tilde(r.path)}</span>}>{r.exists ? <Btn icon="folder" onClick={() => show(r.path)}>Show</Btn> : <Tag>Not on this Mac</Tag>}</Row>)}
        <Row title="What it never touches" hint="Your Documents, Photos, iCloud Drive and Mail; uncommitted changes; unpushed commits; or a folder an agent has open." />
        <Row title="Skill scans" hint="Scans are static and run on this Mac. Nothing in a skill is sent to a language model. SkillSpector's dependency check asks api.osv.dev about the package names and versions a skill lists." />
      </Group>
      <Group>
        <Row title="Afterward's own data" hint={info ? <><span className="mono">{tilde(info.dir)}</span> · {bytes(info.bytes)}</> : "…"}>{info && <Btn icon="folder" onClick={() => show(info.dir)}>Show</Btn>}</Row>
        <Row title="Removed skills" hint={info ? <span className="mono">{tilde(info.quarantine)}</span> : "…"} />
        <Row title="Reset preferences" hint="Puts every setting back to its default. Your agents, folders and removed skills are not touched."><Btn icon="refresh" danger onClick={() => setReset(true)}>Reset…</Btn></Row>
      </Group>
      <Confirm open={reset} title="Reset preferences?" confirm="Reset" body="Appearance, notifications, limits and the other settings go back to their defaults. This cannot be undone, but nothing on disk outside Afterward's settings changes."
        onCancel={() => setReset(false)} onConfirm={async () => { await call("settings", "reset", undefined, () => ({})); setReset(false); window.location.reload(); }} />
    </>
  );
}
