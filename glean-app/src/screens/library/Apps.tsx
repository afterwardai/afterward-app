import { useMemo, useState } from "react";
import { Btn, Card, Drawer, Empty, Page, StatStrip, Table, Tag, useLoad, type Col } from "../../kit";
import { call } from "../../api";
import { bytes } from "../../format";
import { ActionUI, Check, Chips, plural, sampleOutcome, SearchBox, since, tilde, TierTag, useAction, useSet } from "./shared";
import type { App, AppsScan, Leftover, Orphan } from "./types";
import { Go as Link, href, useParam } from "../../links";

type Filter = "all" | "unused" | "large" | "homebrew" | "dev";
const FILTERS: { id: Filter; label: string }[] = [
  { id: "all", label: "All" }, { id: "unused", label: "Not opened in 90 days" }, { id: "large", label: "Large" }, { id: "homebrew", label: "From Homebrew" }, { id: "dev", label: "Developer tools" },
];
const MATCH: Record<Filter, (a: App) => boolean> = {
  all: () => true, unused: (a) => a.days_unused === null || a.days_unused >= 90, large: (a) => a.bytes >= 1e9, homebrew: (a) => a.source === "Homebrew", dev: (a) => a.developer_tool,
};

const lo = (kind: string, name: string, mb: number): Leftover => ({ kind, path: `/Users/me/Library/${kind}/${name}`, bytes: mb * 1e6, holds_data: ["Application Support", "Containers", "Group Containers"].includes(kind), tier: ["Application Support", "Containers", "Group Containers"].includes(kind) ? "onlyHere" : "rebuildable" });
const sApp = (name: string, id: string, v: string, source: App["source"], mb: number, days: number | null, left: Leftover[], extra: Partial<App> = {}): App => {
  const lb = left.reduce((a, l) => a + l.bytes, 0);
  return { name, path: `/Applications/${name}.app`, bundle_id: id, version: v, source, cask: name.toLowerCase().replace(/ /g, "-"), bytes: mb * 1e6, last_opened: days === null ? null : new Date(Date.now() - days * 864e5).toISOString(), days_unused: days, leftovers: left, leftover_bytes: lb, total_bytes: mb * 1e6 + lb, removable: !id.startsWith("com.apple.") || source === "App Store", developer_tool: false, running: false, ...extra };
};
const sample = (): AppsScan => ({
  supported: true, orphan_bytes: 140e6 * 3,
  orphans: [0, 1, 2].map((i) => ({ bundle_id: `com.vendor${i}.oldapp`, bytes: 140e6, holds_data: i === 0, leftovers: [lo("Application Support", `com.vendor${i}.oldapp`, 140)] })),
  apps: [
    sApp("Docker", "com.docker.docker", "4.50", "Homebrew", 2100, 4, [lo("Containers", "com.docker.docker", 24600)], { developer_tool: true, running: true }),
    sApp("Xcode", "com.apple.dt.Xcode", "26.1", "App Store", 14200, 2, [lo("Caches", "com.apple.dt.Xcode", 9800)], { developer_tool: true }),
    sApp("Photoshop 2023", "com.adobe.Photoshop", "24.7", "Download", 6400, 430, [lo("Application Support", "Adobe Photoshop 2023", 1200), lo("Caches", "com.adobe.Photoshop", 300)]),
    sApp("Visual Studio Code", "com.microsoft.VSCode", "1.98", "Homebrew", 412, 1, [lo("Application Support", "Code", 1800)], { developer_tool: true }),
    sApp("Figma", "com.figma.Desktop", "124.3", "Homebrew", 412, 210, [lo("Application Support", "Figma", 1100), lo("Caches", "com.figma.Desktop", 380), lo("Preferences", "com.figma.Desktop.plist", 0.004)]),
    sApp("Spotify", "com.spotify.client", "1.2.60", "Download", 388, 21, [lo("Application Support", "Spotify", 1400), lo("Caches", "com.spotify.client", 700)]),
    sApp("OBS Studio", "com.obsproject.obs-studio", "31.0", "Homebrew", 312, 150, [lo("Application Support", "obs-studio", 640)]),
    sApp("Safari", "com.apple.Safari", "18.1", "Download", 90, 0, [], {}),
  ].sort((a, b) => b.total_bytes - a.total_bytes),
});

/** The app's own icon, or its first letter when it has none we can read. */
const AppIcon = ({ app }: { app: App }) => app.icon
  ? <img className="lib-ico" src={app.icon} alt="" />
  : <span className="lib-ico letter" aria-hidden="true">{app.name.charAt(0).toUpperCase()}</span>;

export function Apps() {
  const state = useLoad(() => call<AppsScan>("library", "apps_scan", {}, sample), []);
  return <Page title="Apps" subtitle="Uninstall apps, and everything they left behind" state={state}
    actions={<Btn icon="scan" onClick={state.reload} busy={state.loading}>{state.loading ? "Scanning…" : "Scan again"}</Btn>}>{(d) => <Body d={d} reload={state.reload} />}</Page>;
}

function Body({ d, reload }: { d: AppsScan; reload: () => void }) {
  const [filter, setFilter] = useState<Filter>("all");
  const [q, setQ] = useState("");
  const [open, setOpen] = useParam("app");
  const [orphans, setOrphans] = useState(false);
  const checked = useSet();
  const skipped = useSet();               // leftovers the person unticked, by path
  const [orphanPick, setOrphanPick] = useState<Set<string>>(new Set());
  const act = useAction("apps_remove", () => sampleOutcome([{ name: "Figma", path: "/Applications/Figma.app", kind: "App", bytes: 412e6 }, { name: "Figma, Caches", path: "/Users/me/Library/Caches/com.figma.Desktop", kind: "Caches", bytes: 380e6 }]), () => { checked.replace([]); setOrphans(false); setOpen(null); reload(); });

  const rows = useMemo(() => d.apps.filter((a) => MATCH[filter](a) && (!q || a.name.toLowerCase().includes(q.toLowerCase()))), [d.apps, filter, q]);
  const unused = d.apps.filter((a) => a.removable && MATCH.unused(a));
  const cur = d.apps.find((a) => a.path === open || a.name === open) ?? null;
  const picked = d.apps.filter((a) => checked.has(a.path));

  if (!d.supported) return <Empty title="Apps are listed on macOS only">Afterward reads the Applications folders and your Library folder to find what each app leaves behind. Use Files and Models on this system.</Empty>;

  const removeApps = (apps: App[], bundle: boolean) => act.review({
    apps: apps.map((a) => ({ path: a.path, include_bundle: bundle, leftovers: a.leftovers.filter((l) => !skipped.has(l.path)).map((l) => l.path) })),
  });
  const cols: Col<App>[] = [
    { id: "pick", label: "", width: "32px", render: (a) => <Check on={checked.has(a.path)} onChange={() => checked.toggle(a.path)} label={`Select ${a.name}`} disabled={!a.removable} /> },
    { id: "name", label: "App", sort: (a, b) => a.name.localeCompare(b.name), render: (a) => <span className="lib-app"><AppIcon app={a} /><span className="lib-name"><b><Link to={href("cleanup", "apps", { app: a.path })}>{a.name}</Link></b><small>{a.version ? `Version ${a.version}` : a.bundle_id}</small></span></span> },
    { id: "src", label: "Source", render: (a) => <Tag>{a.source}</Tag> },
    { id: "size", label: "App", align: "right", sort: (a, b) => a.bytes - b.bytes, render: (a) => <span className="num">{bytes(a.bytes)}</span> },
    { id: "left", label: "Leftovers", align: "right", sort: (a, b) => a.leftover_bytes - b.leftover_bytes, render: (a) => a.leftover_bytes > 0 ? <span className={a.leftover_bytes > 5e8 ? "lib-strong" : ""}>{bytes(a.leftover_bytes)}</span> : <span className="faint">None</span> },
    { id: "total", label: "Total", align: "right", sort: (a, b) => a.total_bytes - b.total_bytes, render: (a) => <b>{bytes(a.total_bytes)}</b> },
    { id: "used", label: "Last opened", align: "right", sort: (a, b) => (b.days_unused ?? 1e6) - (a.days_unused ?? 1e6), render: (a) => <span className="dim num">{since(a.last_opened)}</span> },
  ];

  return <>
    <StatStrip stats={[
      { label: "Apps", value: String(d.apps.length), note: `${bytes(d.apps.reduce((s, a) => s + a.bytes, 0))} installed` },
      { label: "Leftover files", value: bytes(d.apps.reduce((s, a) => s + a.leftover_bytes, 0)), note: "in your Library, from apps still installed" },
      { label: "Not opened in 90 days", value: String(unused.length), note: `${bytes(unused.reduce((s, a) => s + a.total_bytes, 0))} with leftovers` },
      { label: "From apps you removed", value: bytes(d.orphan_bytes), note: plural(d.orphans.length, "app") },
    ]} />
    {d.orphan_bytes > 0 && <Card pad><div className="lib-banner">
      <span><b>{bytes(d.orphan_bytes)} is left over from {plural(d.orphans.length, "app")} you already removed.</b><small className="dim">Preferences, caches and support folders nothing uses any more.</small></span>
      <Btn icon="trash" primary onClick={() => { setOrphanPick(new Set(d.orphans.filter((o) => !o.holds_data).map((o) => o.bundle_id))); setOrphans(true); }}>Review leftovers</Btn>
    </div></Card>}
    <div className="lib-bar"><Chips label="Filter apps" value={filter} onChange={setFilter} options={FILTERS.map((f) => ({ ...f, label: f.id === "all" ? `All ${d.apps.length}` : `${f.label} · ${d.apps.filter(MATCH[f.id]).length}` }))} /><SearchBox value={q} onChange={setQ} label="Search apps" /></div>
    <Card><Table cols={cols} rows={rows} rowKey={(a) => a.path} onRow={(a) => setOpen(a.path)} selected={cur?.path ?? null} empty="No app matches. Clear the search or pick All." /></Card>
    <div className="lib-sel">
      <span className="dim">{picked.length ? `${plural(picked.length, "app")} · ${bytes(picked.reduce((s, a) => s + a.total_bytes, 0))}` : "Tick apps to remove several at once."}</span>
      <Btn icon="trash" primary disabled={!picked.length || act.busy} onClick={() => removeApps(picked, true)}>Review removal of {plural(picked.length, "app")}</Btn>
    </div>
    <Drawer open={!!open && !cur} onClose={() => setOpen(null)} title="Not found"><p className="dim">This app is not in your Applications folders now.</p></Drawer>
    <Drawer open={!!cur} onClose={() => setOpen(null)} title={cur?.name}>{cur && <Inspector a={cur} skipped={skipped} onRemove={(b) => removeApps([cur], b)} busy={act.busy} />}</Drawer>
    <Drawer open={orphans} onClose={() => setOrphans(false)} title="Leftovers of removed apps">
      <p className="dim">Folders named after apps that are no longer installed. Ones that cannot hold your work start ticked; check the others before you remove them.</p>
      <OrphanList orphans={d.orphans} pick={orphanPick} set={setOrphanPick} />
      <div className="acts"><Btn icon="trash" primary disabled={!orphanPick.size || act.busy} onClick={() => act.review({ orphans: [...orphanPick] })}>Review removal · {bytes(d.orphans.filter((o) => orphanPick.has(o.bundle_id)).reduce((s, o) => s + o.bytes, 0))}</Btn></div>
    </Drawer>
    <ActionUI a={act} title={(o) => `Remove ${plural(o.items.length, "item")}?`} confirm={(o) => `Move ${bytes(o.bytes)} to the Trash`}
      extra={act.plan?.out.items.some((i) => ["Application Support", "Containers", "Group Containers"].includes(i.kind)) ? <p className="lib-note">Includes folders that can hold your own data. Check them first.</p> : null} />

  </>;
}

function OrphanList({ orphans, pick, set }: { orphans: Orphan[]; pick: Set<string>; set: (s: Set<string>) => void }) {
  const flip = (id: string) => { const n = new Set(pick); if (n.has(id)) n.delete(id); else n.add(id); set(n); };
  return <ul className="lib-list">{orphans.map((o) => <li key={o.bundle_id}>
    <Check on={pick.has(o.bundle_id)} onChange={() => flip(o.bundle_id)} label={`Select ${o.bundle_id}`} />
    <span className="grow"><b>{o.bundle_id}</b><small className="dim">{[...new Set(o.leftovers.map((l) => l.kind))].join(", ")}</small></span>
    {o.holds_data && <Tag tone="amber">May hold data</Tag>}<span className="num">{bytes(o.bytes)}</span></li>)}</ul>;
}

function note(a: App): string {
  if (!a.removable) return "macOS includes this app, so Afterward leaves it alone.";
  if (a.running) return `${a.name} is open. Quit it before you remove the app itself.`;
  if (a.source === "App Store") return "Safe to remove. Download it again from the App Store whenever you like.";
  if (a.source === "Homebrew") return `Safe to remove. Reinstall it with brew install --cask ${a.cask}.`;
  return "Safe to remove, but check what is marked May hold your data: those folders can hold work that lives only on this Mac.";
}

function Inspector({ a, skipped, onRemove, busy }: { a: App; skipped: ReturnType<typeof useSet>; onRemove: (bundle: boolean) => void; busy: boolean }) {
  const kept = a.leftovers.filter((l) => !skipped.has(l.path));
  const keptBytes = kept.reduce((s, l) => s + l.bytes, 0);
  return <>
    <div className="lib-tags"><TierTag tier="rebuildable" label="Reinstallable" /><Tag>{a.source}</Tag>{a.running && <Tag tone="amber">Open now</Tag>}</div>
    <dl className="kv"><dt>Version</dt><dd>{a.version || "Unknown"}</dd><dt>Bundle id</dt><dd className="mono">{a.bundle_id}</dd><dt>Where</dt><dd className="mono">{tilde(a.path)}</dd><dt>Last opened</dt><dd>{since(a.last_opened)}</dd><dt>App</dt><dd>{bytes(a.bytes)}</dd></dl>
    <p className="lib-note">{note(a)}</p>
    {a.leftovers.length > 0 ? <>
      <b>What goes with it · {bytes(a.leftover_bytes)}</b>
      <ul className="lib-list">{a.leftovers.map((l) => <li key={l.path}>
        <Check on={!skipped.has(l.path)} onChange={() => skipped.toggle(l.path)} label={`Include ${l.kind}`} />
        <span className="grow"><b>{l.kind} {l.holds_data && <Tag tone="amber">May hold your data</Tag>}</b><small className="mono dim">{tilde(l.path)}</small></span><span className="num">{bytes(l.bytes)}</span></li>)}</ul>
    </> : <p className="dim">No leftover files found for this app.</p>}
    <div className="lib-stack">
      <Btn icon="trash" primary disabled={!a.removable || a.running || busy} onClick={() => onRemove(true)}>Remove app and leftovers · {bytes(a.bytes + keptBytes)}</Btn>
      <Btn icon="trash" disabled={!a.removable || !kept.length || busy} onClick={() => onRemove(false)}>Remove leftovers only · {bytes(keptBytes)}</Btn>
    </div>
  </>;
}

